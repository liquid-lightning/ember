use std::time::Duration;

use k8s_openapi::api::apps::v1::StatefulSet;
use k8s_openapi::api::core::v1::{PersistentVolumeClaim, Secret, Service};
use kube::api::{DeleteParams, Patch, PatchParams};
use kube::{Api, Client};

use crate::manifests::{
    build_certs_secret, build_service, build_stateful_set, pvc_name, resource_name, secret_name,
};
use crate::spec::NodeDeploymentSpec;
use crate::status::{phase_of, NodePhase};

const FIELD_MANAGER: &str = "ember";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Kube(#[from] kube::Error),
    #[error("node {0} did not become ready within the timeout")]
    Timeout(String),
}

#[derive(Clone)]
pub struct NodeScheduler {
    client: Client,
}

impl NodeScheduler {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    pub async fn create_node(&self, spec: &NodeDeploymentSpec) -> Result<(), Error> {
        let patch_params = PatchParams::apply(FIELD_MANAGER);

        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &spec.namespace);
        secrets
            .patch(
                &secret_name(&spec.node_id),
                &patch_params,
                &Patch::Apply(build_certs_secret(spec)),
            )
            .await?;

        let services: Api<Service> = Api::namespaced(self.client.clone(), &spec.namespace);
        services
            .patch(
                &resource_name(&spec.node_id),
                &patch_params,
                &Patch::Apply(build_service(spec)),
            )
            .await?;

        let statefulsets: Api<StatefulSet> = Api::namespaced(self.client.clone(), &spec.namespace);
        statefulsets
            .patch(
                &resource_name(&spec.node_id),
                &patch_params,
                &Patch::Apply(build_stateful_set(spec)),
            )
            .await?;

        Ok(())
    }

    pub async fn delete_node(&self, node_id: &str, namespace: &str) -> Result<(), Error> {
        let dp = DeleteParams::default();

        let statefulsets: Api<StatefulSet> = Api::namespaced(self.client.clone(), namespace);
        ignore_not_found(statefulsets.delete(&resource_name(node_id), &dp).await)?;

        let services: Api<Service> = Api::namespaced(self.client.clone(), namespace);
        ignore_not_found(services.delete(&resource_name(node_id), &dp).await)?;

        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), namespace);
        ignore_not_found(secrets.delete(&secret_name(node_id), &dp).await)?;

        let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(self.client.clone(), namespace);
        ignore_not_found(pvcs.delete(&pvc_name(node_id), &dp).await)?;

        Ok(())
    }

    /// Patches `.spec.replicas` directly, leaving PVC/Secret/Service
    /// untouched. Used by the idle reaper (`replicas = 0`) and
    /// `node_proxy`'s wake path (`replicas = 1`). A merge patch to a single
    /// field is idempotent — redundant concurrent calls are harmless.
    pub async fn scale(&self, node_id: &str, namespace: &str, replicas: i32) -> Result<(), Error> {
        let statefulsets: Api<StatefulSet> = Api::namespaced(self.client.clone(), namespace);
        let patch = serde_json::json!({ "spec": { "replicas": replicas } });
        statefulsets
            .patch(
                &resource_name(node_id),
                &PatchParams::default(),
                &Patch::Merge(patch),
            )
            .await?;
        Ok(())
    }

    pub async fn get_phase(&self, node_id: &str, namespace: &str) -> Result<NodePhase, Error> {
        let statefulsets: Api<StatefulSet> = Api::namespaced(self.client.clone(), namespace);
        match statefulsets.get_opt(&resource_name(node_id)).await? {
            Some(sts) => Ok(phase_of(Some(&sts))),
            None => Ok(NodePhase::NotFound),
        }
    }

    pub async fn wait_ready(
        &self,
        node_id: &str,
        namespace: &str,
        timeout: Duration,
    ) -> Result<(), Error> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if self.get_phase(node_id, namespace).await? == NodePhase::Running {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(Error::Timeout(node_id.to_string()));
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

fn ignore_not_found<T>(result: Result<T, kube::Error>) -> Result<(), Error> {
    match result {
        Ok(_) => Ok(()),
        Err(kube::Error::Api(e)) if e.code == 404 => Ok(()),
        Err(e) => Err(e.into()),
    }
}
