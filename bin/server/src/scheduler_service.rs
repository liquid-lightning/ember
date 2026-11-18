use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bip39::Mnemonic;
use domain::ca::CertificateAuthority;
use domain::registry::{NewNode, Registry};
use proto::cln::node_client::NodeClient;
use proto::cln::ConnectRequest;
use proto::ember::scheduler::v1::scheduler_server::Scheduler;
use proto::ember::scheduler::v1::{
    ChallengeRequest, ChallengeResponse, DeleteNodeRequest, DeleteNodeResponse, ListNodesRequest,
    ListNodesResponse, NodeInfoRequest, NodeInfoResponse, NodePhase, NodeSummary, RecoveryRequest,
    RecoveryResponse, RegistrationRequest, RegistrationResponse,
};
use rcgen::ExtendedKeyUsagePurpose;
use scheduler::{CertBundle, NodeDeploymentSpec, NodeScheduler};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tonic::{Request, Response, Status};
use uuid::Uuid;

use crate::auth;
use crate::channel_cache::ChannelCache;
use crate::config::Config;

/// How long a `GetChallenge` nonce stays redeemable. Short enough that a
/// leaked/logged challenge is useless well before anyone could act on it;
/// long enough to cover a slow mobile round trip through CSR generation.
const CHALLENGE_TTL: Duration = Duration::from_secs(300);

/// connect_to_swap_service retries: 2s, 4s, 8s, 15s, 15s... - about 1.5
/// minutes in all, enough to cover lightningd finishing its own startup.
const SWAP_CONNECT_ATTEMPTS: u32 = 8;
const SWAP_CONNECT_FIRST_RETRY: Duration = Duration::from_secs(2);
const SWAP_CONNECT_MAX_RETRY: Duration = Duration::from_secs(15);

struct PendingChallenge {
    challenge: Vec<u8>,
    issued_at: Instant,
}

pub struct SchedulerService {
    registry: Registry,
    ca: CertificateAuthority,
    k8s: NodeScheduler,
    config: Arc<Config>,
    /// For the connect-to-swap-service-by-default step in `get_node_info`
    /// — the same cache `NodeProxy`/`NodeResolver` use, so this doesn't
    /// open a second, separate connection to a node already dialed
    /// elsewhere.
    channels: Arc<ChannelCache>,
    /// Keyed by the claimed `node_id` (auth pubkey) from `GetChallenge`,
    /// consumed (single use) by the matching `Register`/`Recover` call.
    /// In-memory and per-replica is fine: a challenge is only ever redeemed
    /// moments after it's issued, by the same client that just asked for
    /// it, so losing pending challenges on a restart or load-balancing
    /// across replicas just means a harmless retry, never an auth bypass.
    challenges: Mutex<HashMap<Vec<u8>, PendingChallenge>>,
}

impl SchedulerService {
    pub fn new(
        registry: Registry,
        ca: CertificateAuthority,
        k8s: NodeScheduler,
        channels: Arc<ChannelCache>,
        config: Arc<Config>,
    ) -> Self {
        Self {
            registry,
            ca,
            k8s,
            config,
            channels,
            challenges: Mutex::new(HashMap::new()),
        }
    }

    /// Fire-and-forget: connects `node` to the configured swap service by
    /// peer address, no channel. Called from `get_node_info` whenever a
    /// node transitions into `Running` (first boot or waking from idle) -
    /// never surfaced as an error to the caller, since `get_node_info`
    /// itself must not fail just because the swap service happens to be
    /// unreachable right now. No-op if `ember-cli set-swap-service` has
    /// never configured one.
    fn connect_to_swap_service(&self, grpc_addr: String) {
        let registry = self.registry.clone();
        let channels = self.channels.clone();
        tokio::spawn(async move {
            let (node_id, addr) = match registry.swap_service().await {
                Ok(Some(pair)) => pair,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!(error = %e, "reading swap service config");
                    return;
                }
            };
            let Some((host, port)) = addr.rsplit_once(':') else {
                tracing::warn!(addr, "swap service addr must be host:port");
                return;
            };
            let Ok(port) = port.parse::<u32>() else {
                tracing::warn!(addr, "swap service addr port must be numeric");
                return;
            };
            // Retried: "Running" means the pod's gRPC port is up, but
            // lightningd can still be finishing startup (or the swap node
            // briefly unreachable), and a single failed attempt would leave
            // the node unconnected until its next wake.
            let mut delay = SWAP_CONNECT_FIRST_RETRY;
            for attempt in 1..=SWAP_CONNECT_ATTEMPTS {
                let result = async {
                    let channel = channels.get_or_connect(&grpc_addr).await?;
                    let mut client = NodeClient::new(channel);
                    client
                        .connect_peer(ConnectRequest {
                            id: node_id.clone(),
                            host: Some(host.to_string()),
                            port: Some(port),
                        })
                        .await?;
                    Ok::<(), Status>(())
                }
                .await;
                match result {
                    Ok(()) => return,
                    Err(e) if attempt < SWAP_CONNECT_ATTEMPTS => {
                        tracing::debug!(error = %e, grpc_addr, attempt, "swap service connect failed, retrying");
                        channels.evict(&grpc_addr);
                        tokio::time::sleep(delay).await;
                        delay = (delay * 2).min(SWAP_CONNECT_MAX_RETRY);
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, grpc_addr, "connecting new node to swap service");
                    }
                }
            }
        });
    }

    fn remember_challenge(&self, node_id: Vec<u8>, challenge: Vec<u8>) {
        let mut pending = self.challenges.lock().unwrap();
        pending.retain(|_, p| p.issued_at.elapsed() < CHALLENGE_TTL);
        pending.insert(
            node_id,
            PendingChallenge {
                challenge,
                issued_at: Instant::now(),
            },
        );
    }

    /// Looks up (and consumes) the challenge issued for `node_id`, checks it
    /// matches what the caller is presenting back, then verifies `signature`
    /// over it. This is ember's entire proof that a `Register`/`Recover`
    /// caller controls the auth key it claims as `node_id` — see
    /// `domain::auth::verify_challenge_signature`.
    fn verify_and_consume_challenge(
        &self,
        node_id: &[u8],
        challenge: &[u8],
        signature: &[u8],
    ) -> Result<(), Status> {
        let expected = {
            let mut pending = self.challenges.lock().unwrap();
            pending.retain(|_, p| p.issued_at.elapsed() < CHALLENGE_TTL);
            pending.remove(node_id).map(|p| p.challenge)
        }
        .ok_or_else(|| {
            Status::invalid_argument(
                "no pending challenge for this node_id (expired, or GetChallenge was never called)",
            )
        })?;

        if expected != challenge {
            return Err(Status::invalid_argument(
                "challenge does not match the one issued for this node_id",
            ));
        }

        domain::auth::verify_challenge_signature(node_id, challenge, signature)
            .map_err(|e| Status::permission_denied(e.to_string()))
    }

    /// Shared by `Register` and a never-before-seen `Recover`: provisions a
    /// fresh StatefulSet/Service/Secret seeded with an `hsm_secret` derived
    /// from a mnemonic, recording `auth_pubkey` so a later `Recover` can
    /// find this exact node again instead of provisioning a disjoint new
    /// one (see `recover` below).
    async fn provision_node(
        &self,
        network: &str,
        mnemonic: &Mnemonic,
        auth_pubkey: &[u8],
    ) -> Result<Uuid, Status> {
        // A provisioning or idle-stopped node still holds a PVC/StatefulSet,
        // so the cap counts every row regardless of phase. Check-then-insert,
        // not atomic under concurrent Registers racing this exact boundary -
        // same accepted-race tradeoff as the idle reaper's own queries, fine
        // for a soft cap whose default (20) is nowhere near register() call
        // volume.
        let max_nodes = self.registry.max_nodes().await.map_err(internal)?;
        let current_nodes = self.registry.count_nodes().await.map_err(internal)?;
        if current_nodes >= i64::from(max_nodes) {
            return Err(Status::resource_exhausted(format!(
                "maximum number of nodes ({max_nodes}) reached"
            )));
        }

        let node_id = Uuid::new_v4();
        let node_id_str = node_id.to_string();

        let issued = self
            .ca
            .issue_server_cert(&node_id_str, &self.config.namespace)
            .map_err(internal)?;

        let network = if network.is_empty() {
            self.config.network.clone()
        } else {
            network.to_string()
        };

        let (swap_service_node_id, _) = self
            .registry
            .swap_service()
            .await
            .map_err(internal)?
            .unzip();

        tracing::info!(
            node_id = %node_id,
            %network,
            image = %self.config.cln_image,
            "provisioning new node"
        );

        let spec = NodeDeploymentSpec {
            node_id: node_id_str.clone(),
            namespace: self.config.namespace.clone(),
            image: self.config.cln_image.clone(),
            network,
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
            assetswap_provider: swap_service_node_id,
            assetchan_assets: self.config.issued_asset_ids(),
            pricetiers_ember_url: Some(self.config.internal_url.clone()),
        };

        self.k8s.create_node(&spec).await.map_err(internal)?;

        let grpc_addr = format!(
            "{}.{}.svc.cluster.local:{}",
            scheduler::resource_name(&node_id_str),
            self.config.namespace,
            scheduler::GRPC_PORT
        );

        self.registry
            .insert(NewNode {
                id: node_id,
                user_id: &hex::encode(auth_pubkey),
                namespace: &self.config.namespace,
                phase: db_phase(NodePhase::Provisioning),
                grpc_addr: &grpc_addr,
                cert_secret_ref: &scheduler::secret_name(&node_id_str),
                auth_pubkey,
            })
            .await
            .map_err(internal)?;

        tracing::info!(node_id = %node_id, "node created, waiting for it to come up");
        Ok(node_id)
    }

    /// Counter-signs a device CSR into a cert for `node_id`, with the
    /// client-auth EKU every post-registration call authenticates with.
    fn issue_device_cert(
        &self,
        csr: &[u8],
        node_id: Uuid,
    ) -> Result<domain::ca::IssuedCert, Status> {
        let csr_pem = std::str::from_utf8(csr)
            .map_err(|_| Status::invalid_argument("csr must be a UTF-8 PEM string"))?;
        self.ca
            .sign_csr(
                csr_pem,
                &auth::device_cn(node_id),
                &[ExtendedKeyUsagePurpose::ClientAuth],
            )
            .map_err(internal)
    }
}

#[tonic::async_trait]
impl Scheduler for SchedulerService {
    async fn get_challenge(
        &self,
        request: Request<ChallengeRequest>,
    ) -> Result<Response<ChallengeResponse>, Status> {
        let node_id = request.into_inner().node_id;
        if node_id.len() != 33 {
            return Err(Status::invalid_argument(
                "node_id must be a 33-byte compressed secp256k1 pubkey",
            ));
        }

        let challenge = domain::challenge::generate();
        self.remember_challenge(node_id, challenge.clone());
        Ok(Response::new(ChallengeResponse { challenge }))
    }

    async fn register(
        &self,
        request: Request<RegistrationRequest>,
    ) -> Result<Response<RegistrationResponse>, Status> {
        let req = request.into_inner();
        self.verify_and_consume_challenge(&req.node_id, &req.challenge, &req.signature)?;

        let mnemonic = domain::mnemonic::parse_mnemonic(&req.mnemonic)
            .map_err(|e| Status::invalid_argument(e.to_string()))?;

        let node_id = self
            .provision_node(&req.network, &mnemonic, &req.node_id)
            .await?;
        let issued = self.issue_device_cert(&req.csr, node_id)?;

        Ok(Response::new(RegistrationResponse {
            node_id: node_id.to_string(),
            mnemonic: req.mnemonic,
            device_cert: issued.cert_pem,
            device_key: issued.key_pem,
            rune: String::new(),
            creds: Vec::new(),
        }))
    }

    async fn recover(
        &self,
        request: Request<RecoveryRequest>,
    ) -> Result<Response<RecoveryResponse>, Status> {
        let req = request.into_inner();
        self.verify_and_consume_challenge(&req.node_id, &req.challenge, &req.signature)?;
        // Validated for a fast, clear error on garbage input; its content
        // plays no further role here — recovery reattaches to the
        // existing node found by `auth_pubkey` below, it never
        // re-provisions from this mnemonic (see the doc comment on
        // `provision_node`, and the plan note on the orphaning bug this
        // replaces).
        domain::mnemonic::parse_mnemonic(&req.mnemonic)
            .map_err(|e| Status::invalid_argument(e.to_string()))?;

        let record = self
            .registry
            .get_by_auth_pubkey(&req.node_id)
            .await
            .map_err(internal)?
            .ok_or_else(|| Status::not_found("no node registered for this node_id"))?;

        tracing::info!(node_id = %record.id, phase = %record.phase, "recovered existing node");
        let issued = self.issue_device_cert(&req.csr, record.id)?;

        Ok(Response::new(RecoveryResponse {
            node_id: record.id.to_string(),
            device_cert: issued.cert_pem,
            device_key: issued.key_pem,
            rune: String::new(),
            creds: Vec::new(),
        }))
    }

    async fn get_node_info(
        &self,
        request: Request<NodeInfoRequest>,
    ) -> Result<Response<NodeInfoResponse>, Status> {
        // The request's own `node_id` field is accepted on the wire for
        // backward compatibility but ignored: every caller can only ever
        // see its own node now, identified by its device certificate (see
        // `auth::device_node_id`), not an arbitrary id it happens to pass.
        let id = auth::device_node_id(&request)?;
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

        // A device asking about its own stopped (idle-reaped) node is the
        // user coming back: start waking it here instead of only reporting
        // Stopped. Clients (light-app's awaitNodeReady) poll NodeInfo until
        // the node is Running *before* making any proxied CLN call - the
        // only other thing that wakes a node (NodeResolver::wake) - so
        // without this they'd wait on a node nobody ever scales back up.
        // Non-blocking: scale to 1 and report Provisioning; the client's
        // next polls see it move to Running.
        let live_phase = if live_phase == scheduler::NodePhase::Stopped {
            tracing::info!(node_id = %id, "waking stopped node (NodeInfo)");
            self.k8s
                .scale(&record.id.to_string(), &record.namespace, 1)
                .await
                .map_err(|e| {
                    tracing::warn!(node_id = %id, error = %e, "failed to scale node up");
                    Status::unavailable(format!("waking node: {e}"))
                })?;
            // Counts as activity: otherwise the node's last_activity is
            // still from before it was reaped, and the next reaper tick
            // would scale it straight back down once it's Running.
            let _ = self.registry.touch_activity(id).await;
            scheduler::NodePhase::Provisioning
        } else {
            live_phase
        };
        let phase = proto_phase(live_phase);

        let phase_str = db_phase(phase);
        if phase_str != record.phase {
            if phase == NodePhase::Running {
                tracing::info!(node_id = %id, from = %record.phase, "node is up");
            } else {
                tracing::info!(node_id = %id, from = %record.phase, to = phase_str, "node phase changed");
            }
            // A transition into Running - whether this is the node's first
            // boot or it just woke from idle, either way its peer
            // connections (if any) were just dropped, so connect it to
            // the swap service again. No-op (never surfaced to the
            // caller) if `ember-cli set-swap-service` hasn't configured one.
            if phase == NodePhase::Running {
                // Drop any channel cached from before the node stopped, and
                // restart the idle clock from the moment it's usable.
                self.channels.evict(&record.grpc_addr);
                let _ = self.registry.touch_activity(id).await;
                self.connect_to_swap_service(record.grpc_addr.clone());
            }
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
        let id = auth::device_node_id(&request)?;
        let nodes = match self.registry.get(id).await.map_err(internal)? {
            Some(record) => vec![NodeSummary {
                node_id: record.id.to_string(),
                phase: db_phase_to_proto(&record.phase) as i32,
                created_at: format_rfc3339(record.created_at),
            }],
            None => Vec::new(),
        };

        Ok(Response::new(ListNodesResponse { nodes }))
    }

    async fn delete_node(
        &self,
        request: Request<DeleteNodeRequest>,
    ) -> Result<Response<DeleteNodeResponse>, Status> {
        let id = auth::device_node_id(&request)?;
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
        tracing::info!(node_id = %id, "node deleted");

        Ok(Response::new(DeleteNodeResponse {}))
    }
}

fn internal(err: impl std::fmt::Display) -> Status {
    Status::internal(err.to_string())
}

fn format_rfc3339(timestamp: OffsetDateTime) -> String {
    timestamp
        .format(&Rfc3339)
        .unwrap_or_else(|_| timestamp.unix_timestamp().to_string())
}

fn proto_phase(phase: scheduler::NodePhase) -> NodePhase {
    match phase {
        scheduler::NodePhase::Provisioning => NodePhase::Provisioning,
        scheduler::NodePhase::Running => NodePhase::Running,
        scheduler::NodePhase::Stopped => NodePhase::Stopped,
        // A registry row with no matching StatefulSet is an anomaly
        // (e.g. a crash mid-create), not a clean "stopped" state.
        scheduler::NodePhase::NotFound => NodePhase::Failed,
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
