use std::sync::Arc;

use bip39::Mnemonic;
use domain::ca::CertificateAuthority;
use domain::registry::{NewNode, Registry};
use orchestrator::{CertBundle, NodeDeploymentSpec, NodeOrchestrator};
use proto::ember::orchestrator::v1::orchestrator_server::Orchestrator;
use proto::ember::orchestrator::v1::{
    ChallengeRequest, ChallengeResponse, DeleteNodeRequest, DeleteNodeResponse, ListNodesRequest,
    ListNodesResponse, NodeInfoRequest, NodeInfoResponse, NodePhase, NodeSummary, RecoveryRequest,
    RecoveryResponse, RegistrationRequest, RegistrationResponse,
};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tonic::{Request, Response, Status};
use uuid::Uuid;

use crate::auth;
use crate::config::Config;

pub struct OrchestratorService {
    registry: Registry,
    ca: CertificateAuthority,
    k8s: NodeOrchestrator,
    config: Arc<Config>,
}

impl OrchestratorService {
    pub fn new(
        registry: Registry,
        ca: CertificateAuthority,
        k8s: NodeOrchestrator,
        config: Arc<Config>,
    ) -> Self {
        Self {
            registry,
            ca,
            k8s,
            config,
        }
    }

    /// Shared by `Register` and `Recover`: both provision a
    /// fresh StatefulSet/Service/Secret seeded with a `hsm_secret`
    /// derived from a mnemonic — the only difference is where the
    /// mnemonic came from (freshly generated vs. client-supplied).
    async fn provision_node(&self, user_id: &str, mnemonic: &Mnemonic) -> Result<String, Status> {
        let node_id = Uuid::new_v4();
        let node_id_str = node_id.to_string();

        let issued = self
            .ca
            .issue_server_cert(&node_id_str, &self.config.namespace)
            .map_err(internal)?;

        let spec = NodeDeploymentSpec {
            node_id: node_id_str.clone(),
            namespace: self.config.namespace.clone(),
            image: self.config.cln_image.clone(),
            network: self.config.network.clone(),
            storage_size: self.config.storage_size.clone(),
            storage_class: self.config.storage_class.clone(),
            bitcoind_secret_name: self.config.bitcoind_secret_name.clone(),
            certs: CertBundle {
                ca_pem: self.ca.ca_cert_pem().as_bytes().to_vec(),
                ca_key_pem: self.ca.ca_key_pem().as_bytes().to_vec(),
                server_pem: issued.cert_pem.into_bytes(),
                server_key_pem: issued.key_pem.into_bytes(),
            },
            hsm_secret: domain::mnemonic::hsm_secret_file(mnemonic),
        };

        self.k8s.create_node(&spec).await.map_err(internal)?;

        let grpc_addr = format!(
            "{}.{}.svc.cluster.local:{}",
            orchestrator::resource_name(&node_id_str),
            self.config.namespace,
            orchestrator::GRPC_PORT
        );

        self.registry
            .insert(NewNode {
                id: node_id,
                user_id,
                namespace: &self.config.namespace,
                phase: db_phase(NodePhase::Provisioning),
                grpc_addr: &grpc_addr,
                cert_secret_ref: &orchestrator::secret_name(&node_id_str),
            })
            .await
            .map_err(internal)?;

        Ok(node_id_str)
    }
}

#[tonic::async_trait]
impl Orchestrator for OrchestratorService {
    async fn get_challenge(
        &self,
        _request: Request<ChallengeRequest>,
    ) -> Result<Response<ChallengeResponse>, Status> {
        Ok(Response::new(ChallengeResponse {
            challenge: domain::challenge::generate(),
        }))
    }

    async fn register(
        &self,
        request: Request<RegistrationRequest>,
    ) -> Result<Response<RegistrationResponse>, Status> {
        let user_id = auth::user_id(&request)?;
        let mnemonic = domain::mnemonic::generate_mnemonic();

        let node_id = self.provision_node(&user_id, &mnemonic).await?;

        Ok(Response::new(RegistrationResponse {
            node_id,
            mnemonic: mnemonic.to_string(),
            device_cert: String::new(),
            device_key: String::new(),
            rune: String::new(),
            creds: Vec::new(),
        }))
    }

    async fn recover(
        &self,
        request: Request<RecoveryRequest>,
    ) -> Result<Response<RecoveryResponse>, Status> {
        let user_id = auth::user_id(&request)?;
        let mnemonic = domain::mnemonic::parse_mnemonic(&request.into_inner().mnemonic)
            .map_err(|e| Status::invalid_argument(e.to_string()))?;

        let node_id = self.provision_node(&user_id, &mnemonic).await?;

        Ok(Response::new(RecoveryResponse {
            node_id,
            device_cert: String::new(),
            device_key: String::new(),
            rune: String::new(),
            creds: Vec::new(),
        }))
    }

    async fn get_node_info(
        &self,
        request: Request<NodeInfoRequest>,
    ) -> Result<Response<NodeInfoResponse>, Status> {
        let id = parse_node_id(&request.into_inner().node_id)?;
        let record = self
            .registry
            .get(id)
            .await
            .map_err(internal)?
            .ok_or_else(|| Status::not_found("node not found"))?;

        let live_phase = self
            .k8s
            .get_phase(&record.id.to_string(), &record.namespace)
            .await
            .map_err(internal)?;
        let phase = proto_phase(live_phase);

        let phase_str = db_phase(phase);
        if phase_str != record.phase {
            // Best-effort: a failed write here just means the registry
            // reflects stale phase until the next status check.
            let _ = self.registry.set_phase(id, phase_str).await;
        }

        Ok(Response::new(NodeInfoResponse {
            node: Some(NodeSummary {
                node_id: record.id.to_string(),
                phase: phase as i32,
                created_at: format_rfc3339(record.created_at),
            }),
        }))
    }

    async fn list_nodes(
        &self,
        request: Request<ListNodesRequest>,
    ) -> Result<Response<ListNodesResponse>, Status> {
        let user_id = auth::user_id(&request)?;
        let records = self
            .registry
            .list_by_user(&user_id)
            .await
            .map_err(internal)?;

        let nodes = records
            .into_iter()
            .map(|record| NodeSummary {
                node_id: record.id.to_string(),
                phase: db_phase_to_proto(&record.phase) as i32,
                created_at: format_rfc3339(record.created_at),
            })
            .collect();

        Ok(Response::new(ListNodesResponse { nodes }))
    }

    async fn delete_node(
        &self,
        request: Request<DeleteNodeRequest>,
    ) -> Result<Response<DeleteNodeResponse>, Status> {
        let id = parse_node_id(&request.into_inner().node_id)?;
        let record = self
            .registry
            .get(id)
            .await
            .map_err(internal)?
            .ok_or_else(|| Status::not_found("node not found"))?;

        self.k8s
            .delete_node(&record.id.to_string(), &record.namespace)
            .await
            .map_err(internal)?;
        self.registry.delete(id).await.map_err(internal)?;

        Ok(Response::new(DeleteNodeResponse {}))
    }
}

fn parse_node_id(raw: &str) -> Result<Uuid, Status> {
    Uuid::parse_str(raw).map_err(|_| Status::invalid_argument("invalid node_id"))
}

fn internal(err: impl std::fmt::Display) -> Status {
    Status::internal(err.to_string())
}

fn format_rfc3339(timestamp: OffsetDateTime) -> String {
    timestamp
        .format(&Rfc3339)
        .unwrap_or_else(|_| timestamp.unix_timestamp().to_string())
}

fn proto_phase(phase: orchestrator::NodePhase) -> NodePhase {
    match phase {
        orchestrator::NodePhase::Provisioning => NodePhase::Provisioning,
        orchestrator::NodePhase::Running => NodePhase::Running,
        // A registry row with no matching StatefulSet is an anomaly
        // (e.g. a crash mid-create), not a clean "stopped" state.
        orchestrator::NodePhase::NotFound => NodePhase::Failed,
    }
}

fn db_phase(phase: NodePhase) -> &'static str {
    match phase {
        NodePhase::Unspecified => "unspecified",
        NodePhase::Provisioning => "provisioning",
        NodePhase::Running => "running",
        NodePhase::Stopped => "stopped",
        NodePhase::Failed => "failed",
        NodePhase::Deleting => "deleting",
    }
}

fn db_phase_to_proto(phase: &str) -> NodePhase {
    match phase {
        "provisioning" => NodePhase::Provisioning,
        "running" => NodePhase::Running,
        "stopped" => NodePhase::Stopped,
        "failed" => NodePhase::Failed,
        "deleting" => NodePhase::Deleting,
        _ => NodePhase::Unspecified,
    }
}
