// Shared by NodeProxy (every proto/cln/node.proto RPC) and AssetsService
// (the 3 cln.assetswap.v1.AssetSwap-backed RPCs) - both need to resolve the
// caller's own node (by device cert identity), wake it if idled down, and
// get a grpc Channel to it. Factored out rather than duplicated so there's
// one wake/touch-activity code path, not two that could drift.
use std::time::Duration;

use domain::registry::{NodeRecord, Registry};
use scheduler::NodeScheduler;
use tonic::transport::Channel;
use tonic::{Request, Status};

use crate::auth;
use crate::channel_cache::ChannelCache;

#[derive(Clone)]
pub struct NodeResolver {
    registry: Registry,
    channels: std::sync::Arc<ChannelCache>,
    k8s: NodeScheduler,
    wake_timeout: Duration,
}

impl NodeResolver {
    pub fn new(
        registry: Registry,
        channels: std::sync::Arc<ChannelCache>,
        k8s: NodeScheduler,
        wake_timeout: Duration,
    ) -> Self {
        Self {
            registry,
            channels,
            k8s,
            wake_timeout,
        }
    }

    /// Resolves the node the caller's own device certificate identifies
    /// (see `auth::device_node_id`), waking it first if it's been idled
    /// down, and returns both its record and a channel connected to it.
    pub async fn resolve<T>(&self, request: &Request<T>) -> Result<(NodeRecord, Channel), Status> {
        let id = auth::device_node_id(request)?;
        let node = self
            .registry
            .get(id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?
            .ok_or_else(|| Status::not_found("no node registered for this device"))?;

        // The registry's *stored* phase, not a live k8s call — checking
        // live phase on every single proxied RPC would add a k8s API round
        // trip to the hot path. This is only correct as long as `wake`
        // below and the idle reaper (`idle_reaper.rs`) keep it in sync.
        if node.phase == "stopped" {
            self.wake(&node).await?;
        }

        // Best-effort: counts this call as activity whether the node was
        // already running or was just woken, so a freshly-woken node isn't
        // immediately eligible for the next reaper tick.
        let _ = self.registry.touch_activity(id).await;

        let channel = self.channels.get_or_connect(&node.grpc_addr).await?;
        Ok((node, channel))
    }

    /// Scales `node`'s StatefulSet back to 1 replica and blocks until
    /// CLN's gRPC port is accepting connections again. `node.grpc_addr` is
    /// the StatefulSet's own Service DNS name, not a pod IP, so it's still
    /// correct after this returns — no re-fetch needed.
    async fn wake(&self, node: &NodeRecord) -> Result<(), Status> {
        let node_id = node.id.to_string();
        self.k8s
            .scale(&node_id, &node.namespace, 1)
            .await
            .map_err(|e| Status::unavailable(format!("waking node: {e}")))?;
        self.k8s
            .wait_ready(&node_id, &node.namespace, self.wake_timeout)
            .await
            .map_err(|e| Status::unavailable(format!("node did not wake up in time: {e}")))?;
        self.channels.evict(&node.grpc_addr);
        let _ = self.registry.set_phase(node.id, "running").await;
        Ok(())
    }
}
