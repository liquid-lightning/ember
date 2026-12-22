use std::sync::Arc;

use domain::registry::Registry;
use scheduler::NodeScheduler;
use time::OffsetDateTime;

use crate::channel_cache::ChannelCache;
use crate::config::Config;
use crate::node_sync;

/// Scales any `running` node's StatefulSet to 0 replicas once it's gone
/// longer than the configured idle timeout (`Registry::idle_timeout`, a
/// live DB setting `ember-cli set-idle-timeout` controls — not a `Config`
/// value) with no proxied CLN RPC (see `node_proxy::NodeProxy::client_for`,
/// the only thing that calls `Registry::touch_activity`). PVC/Secret/Service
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

    for node in registry.list_running_idle_since(cutoff).await? {
        tracing::info!(
            node_id = %node.id,
            idle_timeout_s = idle_timeout.as_secs(),
            "scaling down idle node"
        );
        // The next catch-up sync is counted from here if the node is at the
        // tip. One stopped before it got there stays due.
        if matches!(node_sync::getinfo(channels, &node).await, Ok(info) if node_sync::is_synced(&info))
        {
            if let Err(e) = registry.mark_synced(node.id).await {
                tracing::warn!(node_id = %node.id, error = %e, "recording node as synced");
            }
        }
        if let Err(e) = k8s.scale(&node.id.to_string(), &node.namespace, 0).await {
            tracing::warn!(node_id = %node.id, error = %e, "failed to scale down idle node");
            continue;
        }
        channels.evict(&node.grpc_addr);
        tracing::info!(node_id = %node.id, "node is down (idle)");
        if let Err(e) = registry.set_phase(node.id, "stopped").await {
            tracing::warn!(
                node_id = %node.id,
                error = %e,
                "scaled down but failed to persist 'stopped' phase",
            );
        }
    }
    Ok(())
}
