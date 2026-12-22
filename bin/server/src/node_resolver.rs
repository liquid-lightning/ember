// Shared by NodeProxy (every proto/cln/node.proto RPC) and AssetsService
// (the cln.assetswap.v1.AssetSwap-backed RPCs) - both need to resolve the
// caller's own node (by device cert identity), wake it if idled down, and
// get a grpc Channel to it. Factored out rather than duplicated so there's
// one wake/touch-activity code path, not two that could drift.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use domain::registry::{NodeRecord, Registry};
use scheduler::NodeScheduler;
use tonic::transport::Channel;
use tonic::{Request, Status};

use crate::auth;
use crate::channel_cache::ChannelCache;
use crate::swap_link;

/// What `ensure_running` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeOutcome {
    AlreadyRunning,
    Woken,
}

#[derive(Clone)]
pub struct NodeResolver {
    registry: Registry,
    channels: std::sync::Arc<ChannelCache>,
    k8s: NodeScheduler,
    wake_timeout: Duration,
    /// One lock per node being woken, so concurrent callers (a burst of
    /// HTLCs for the same node, or an HTLC racing the user's own app) cause
    /// one scale-up: the rest wait on the lock and then find it running.
    waking: Arc<Mutex<HashMap<uuid::Uuid, Arc<tokio::sync::Mutex<()>>>>>,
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
            waking: Arc::new(Mutex::new(HashMap::new())),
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
        if node.phase == "stopped"
            && self.ensure_running(&node, self.wake_timeout).await? == WakeOutcome::Woken
        {
            // Its peer connections were dropped when it stopped.
            if let Ok(Some(fresh)) = self.registry.get(id).await {
                swap_link::spawn_with_retries(self.registry.clone(), self.channels.clone(), fresh);
            }
        }

        // Best-effort: counts this call as activity whether the node was
        // already running or was just woken, so a freshly-woken node isn't
        // immediately eligible for the next reaper tick.
        let _ = self.registry.touch_activity(id).await;

        let channel = self.channels.get_or_connect(&node.grpc_addr).await?;
        Ok((node, channel))
    }

    /// A channel to `node`'s AssetSwap service: assetswap-plugin's own gRPC
    /// server, on a port of its own next to cln-grpc's. Call after
    /// `resolve`, which wakes the node.
    pub async fn assetswap_channel(&self, node: &NodeRecord) -> Result<Channel, Status> {
        self.channels
            .get_or_connect(&scheduler::assetswap_addr(&node.grpc_addr))
            .await
    }

    /// Starts `node` if the registry doesn't record it as running, waiting
    /// at most `timeout` for CLN's gRPC port to accept connections. Shared
    /// by proxied RPCs (`resolve`) and `Wake/WakeNode`; concurrent calls
    /// for one node wait for the first one's wake instead of starting
    /// their own.
    pub async fn ensure_running(
        &self,
        node: &NodeRecord,
        timeout: Duration,
    ) -> Result<WakeOutcome, Status> {
        self.start(node, timeout, true).await
    }

    /// `ensure_running` for a periodic catch-up sync (`node_sync.rs`): the
    /// wake doesn't count as the user being active.
    pub async fn wake_for_sync(
        &self,
        node: &NodeRecord,
        timeout: Duration,
    ) -> Result<WakeOutcome, Status> {
        self.start(node, timeout, false).await
    }

    async fn start(
        &self,
        node: &NodeRecord,
        timeout: Duration,
        is_activity: bool,
    ) -> Result<WakeOutcome, Status> {
        let lock = self.lock_of(node.id);
        let result = tokio::time::timeout(timeout, async {
            let _guard = lock.lock().await;
            // Whoever held the lock before us may have just woken it.
            let current = self
                .registry
                .get(node.id)
                .await
                .map_err(|e| Status::internal(e.to_string()))?
                .ok_or_else(|| Status::not_found("node was deleted"))?;
            if current.phase == "running" {
                return Ok(WakeOutcome::AlreadyRunning);
            }
            self.wake(&current, timeout, is_activity).await?;
            Ok(WakeOutcome::Woken)
        })
        .await
        .unwrap_or_else(|_| Err(Status::deadline_exceeded("node did not wake up in time")));
        self.forget_lock(node.id, lock);
        result
    }

    /// Stops a node that `wake_for_sync` started, unless someone has used it
    /// since `node` was read. Returns whether it was stopped. Holds the
    /// node's wake lock, so a user arriving right now waits, then wakes it.
    pub async fn stop_if_unused(&self, node: &NodeRecord) -> Result<bool, Status> {
        let lock = self.lock_of(node.id);
        let result = {
            let _guard = lock.lock().await;
            self.stop_if_unused_locked(node).await
        };
        self.forget_lock(node.id, lock);
        result
    }

    async fn stop_if_unused_locked(&self, node: &NodeRecord) -> Result<bool, Status> {
        let internal = |e: sqlx::Error| Status::internal(e.to_string());
        let k8s_error = |e: scheduler::Error| Status::unavailable(format!("scaling node: {e}"));
        let Some(current) = self.registry.get(node.id).await.map_err(internal)? else {
            return Ok(false);
        };
        // `provisioning` means the user's app is waiting for it (NodeInfo).
        if current.last_active_at != node.last_active_at || current.phase == "provisioning" {
            return Ok(false);
        }
        let node_id = node.id.to_string();
        self.k8s
            .scale(&node_id, &node.namespace, 0)
            .await
            .map_err(k8s_error)?;
        self.channels.evict(&node.grpc_addr);
        let stopped = self
            .registry
            .set_stopped_if_unused(node.id, node.last_active_at)
            .await
            .map_err(internal)?;
        if !stopped {
            // Someone began using it in between: bring it back.
            self.k8s
                .scale(&node_id, &node.namespace, 1)
                .await
                .map_err(k8s_error)?;
        }
        Ok(stopped)
    }

    fn lock_of(&self, id: uuid::Uuid) -> Arc<tokio::sync::Mutex<()>> {
        self.waking.lock().unwrap().entry(id).or_default().clone()
    }

    /// Drops the map entry once nobody else holds or awaits this lock.
    fn forget_lock(&self, id: uuid::Uuid, lock: Arc<tokio::sync::Mutex<()>>) {
        let mut waking = self.waking.lock().unwrap();
        if Arc::strong_count(&lock) == 2 {
            waking.remove(&id);
        }
    }

    /// Scales `node`'s StatefulSet back to 1 replica and blocks until
    /// CLN's gRPC port is accepting connections again. `node.grpc_addr` is
    /// the StatefulSet's own Service DNS name, not a pod IP, so it's still
    /// correct after this returns — no re-fetch needed. Scaling to 1 is
    /// idempotent, so a node NodeInfo already started is just waited for.
    async fn wake(
        &self,
        node: &NodeRecord,
        timeout: Duration,
        is_activity: bool,
    ) -> Result<(), Status> {
        let node_id = node.id.to_string();
        let started = std::time::Instant::now();
        tracing::info!(node_id = %node.id, "waking stopped node");
        self.k8s
            .scale(&node_id, &node.namespace, 1)
            .await
            .map_err(|e| {
                tracing::warn!(node_id = %node.id, error = %e, "failed to scale node up");
                Status::unavailable(format!("waking node: {e}"))
            })?;
        // Counts as activity, so the next reaper tick doesn't stop it again
        // before whoever woke it gets to use it.
        if is_activity {
            let _ = self.registry.touch_activity(node.id).await;
        }
        self.k8s
            .wait_ready(&node_id, &node.namespace, timeout)
            .await
            .map_err(|e| {
                tracing::warn!(
                    node_id = %node.id,
                    error = %e,
                    timeout_s = timeout.as_secs(),
                    "node did not wake up in time"
                );
                Status::unavailable(format!("node did not wake up in time: {e}"))
            })?;
        tracing::info!(
            node_id = %node.id,
            wake_ms = started.elapsed().as_millis() as u64,
            "node is up (woken)"
        );
        self.channels.evict(&node.grpc_addr);
        let _ = self.registry.set_phase(node.id, "running").await;
        Ok(())
    }
}
