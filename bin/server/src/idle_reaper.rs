use std::sync::Arc;

use domain::registry::{NodeRecord, Registry};
use scheduler::{NodePhase, NodeScheduler};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::channel_cache::ChannelCache;
use crate::config::Config;
use crate::node_sync;

/// Scales the StatefulSet of any node that's up, or still starting, to 0
/// replicas once it's gone longer than the configured idle timeout
/// (`Registry::idle_timeout`, a live DB setting `ember-cli set-idle-timeout`
/// controls — not a `Config` value) with nobody using it or waiting for it
/// (see `Registry::touch_activity` for what counts). PVC/Secret/Service
/// all survive; the next proxied RPC for that node wakes it back up via
/// `node_proxy::NodeProxy::wake`. Nodes in the middle of a catch-up sync
/// (`node_sync.rs`) are left alone until it ends.
pub async fn run(
    registry: Registry,
    k8s: NodeScheduler,
    channels: Arc<ChannelCache>,
    config: Arc<Config>,
) {
    let mut ticker = tokio::time::interval(config.idle_reap_interval);
    loop {
        ticker.tick().await;
        if let Err(e) = reap_once(&registry, &k8s, &channels).await {
            tracing::warn!(error = %e, "idle reaper: failed to query idle nodes");
        }
    }
}

async fn reap_once(
    registry: &Registry,
    k8s: &NodeScheduler,
    channels: &ChannelCache,
) -> Result<(), sqlx::Error> {
    // Read fresh every tick - the whole point of making this a DB-backed
    // setting instead of a Config/env var is that `ember-cli
    // set-idle-timeout` takes effect on the next tick, no restart needed.
    let idle_timeout = registry.idle_timeout().await?;
    let cutoff = OffsetDateTime::now_utc() - idle_timeout;

    for node in registry.list_idle_since(cutoff).await? {
        tracing::info!(
            node_id = %node.id,
            idle_timeout_s = idle_timeout.as_secs(),
            "scaling down idle node"
        );
        stop(registry, k8s, channels, &node).await;
    }
    Ok(())
}

async fn stop(
    registry: &Registry,
    k8s: &NodeScheduler,
    channels: &ChannelCache,
    node: &NodeRecord,
) {
    // The next catch-up sync is counted from here if the node is at the
    // tip. One stopped before it got there stays due.
    if matches!(node_sync::getinfo(channels, node).await, Ok(info) if node_sync::is_synced(&info)) {
        if let Err(e) = registry.mark_synced(node.id).await {
            tracing::warn!(node_id = %node.id, error = %e, "recording node as synced");
        }
    }
    let Some(phase) = scale_down(k8s, node.id, &node.namespace).await else {
        return;
    };
    channels.evict(&node.grpc_addr);
    if let Err(e) = registry.set_phase(node.id, phase).await {
        tracing::warn!(node_id = %node.id, error = %e, phase, "failed to persist node phase");
    }
}

/// Scales the node to 0 replicas. Returns the phase to record for it, or
/// `None` if that failed and the next tick should try again.
async fn scale_down(k8s: &NodeScheduler, id: Uuid, namespace: &str) -> Option<&'static str> {
    let node_id = id.to_string();
    let Err(e) = k8s.scale(&node_id, namespace, 0).await else {
        tracing::info!(node_id, "node is down (idle)");
        return Some("stopped");
    };
    // Without a StatefulSet there's nothing to stop, now or on any later
    // tick. Record it the way NodeInfo does, instead of retrying forever.
    if matches!(
        k8s.get_phase(&node_id, namespace).await,
        Ok(NodePhase::NotFound)
    ) {
        tracing::warn!(node_id, "idle node has no StatefulSet, marking it failed");
        return Some("failed");
    }
    tracing::warn!(node_id, error = %e, "failed to scale down idle node");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{Method, StatusCode, Uri};
    use axum::Json;
    use serde_json::{json, Value};

    /// Just enough of the Kubernetes API for `scale` and `get_phase`: every
    /// StatefulSet exists, except in the namespace "gone". In "broken",
    /// scaling fails.
    async fn fake_k8s() -> NodeScheduler {
        async fn api(method: Method, uri: Uri) -> (StatusCode, Json<Value>) {
            let failure = |code: StatusCode, reason: &str| {
                let status = json!({
                    "kind": "Status", "apiVersion": "v1", "status": "Failure",
                    "reason": reason, "message": reason, "code": code.as_u16(),
                });
                (code, Json(status))
            };
            if uri.path().contains("/namespaces/gone/") {
                return failure(StatusCode::NOT_FOUND, "NotFound");
            }
            if uri.path().contains("/namespaces/broken/") && method == Method::PATCH {
                return failure(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            let statefulset = json!({
                "apiVersion": "apps/v1", "kind": "StatefulSet", "metadata": { "name": "cln" },
                "spec": { "replicas": 1, "selector": {}, "serviceName": "cln", "template": {} },
                "status": { "replicas": 1, "readyReplicas": 1 },
            });
            (StatusCode::OK, Json(statefulset))
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(listener, axum::Router::new().fallback(api))
                .await
                .unwrap();
        });
        let config = kube::Config::new(url.parse().unwrap());
        NodeScheduler::new(kube::Client::try_from(config).unwrap())
    }

    #[tokio::test]
    async fn scale_down_tells_a_missing_node_from_a_failed_call() {
        let k8s = fake_k8s().await;
        let id = Uuid::new_v4();
        assert_eq!(scale_down(&k8s, id, "ember-nodes").await, Some("stopped"));
        // Nothing to retry.
        assert_eq!(scale_down(&k8s, id, "gone").await, Some("failed"));
        // Left for the next tick.
        assert_eq!(scale_down(&k8s, id, "broken").await, None);
    }
}
