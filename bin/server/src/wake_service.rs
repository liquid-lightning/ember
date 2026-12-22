// ember.wake.v1.Wake: the swap-service node's wakeup-plugin calls this
// when it holds an HTLC to forward to a user node that isn't connected,
// usually because the idle reaper stopped it. ember starts the node and
// connects it to the swap service; the plugin then forwards the HTLC. Served
// only on the internal mTLS listener (main.rs), to the one client
// certificate `ember-cli gen-swap-certs` issues (CN ember-swap-waker).
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::ca::SWAP_WAKER_CN;
use domain::registry::Registry;
use proto::ember::wake::v1::wake_server::Wake;
use proto::ember::wake::v1::{WakeNodeRequest, WakeNodeResponse, WakeState};
use tonic::{Request, Response, Status};

use crate::auth;
use crate::channel_cache::ChannelCache;
use crate::node_resolver::{NodeResolver, WakeOutcome};
use crate::swap_link;

/// The longest a caller may ask ember to try for: the swap node holds the
/// sender's HTLC meanwhile, and senders give up on a payment soon after.
pub const MAX_WAKE_WAIT: Duration = Duration::from_secs(60);

pub struct WakeService {
    registry: Registry,
    resolver: NodeResolver,
    channels: Arc<ChannelCache>,
}

impl WakeService {
    pub fn new(registry: Registry, resolver: NodeResolver, channels: Arc<ChannelCache>) -> Self {
        Self {
            registry,
            resolver,
            channels,
        }
    }
}

/// The caller's `timeout_ms`, capped at `MAX_WAKE_WAIT`; 0 means the cap.
pub fn wait_for(timeout_ms: u32) -> Duration {
    match timeout_ms {
        0 => MAX_WAKE_WAIT,
        ms => Duration::from_millis(u64::from(ms)).min(MAX_WAKE_WAIT),
    }
}

#[tonic::async_trait]
impl Wake for WakeService {
    async fn wake_node(
        &self,
        request: Request<WakeNodeRequest>,
    ) -> Result<Response<WakeNodeResponse>, Status> {
        auth::require_cn(&request, SWAP_WAKER_CN)?;
        let started = Instant::now();
        let req = request.into_inner();
        if req.node_id.len() != 33 {
            return Err(Status::invalid_argument(
                "node_id must be a 33-byte compressed pubkey",
            ));
        }
        let deadline = started + wait_for(req.timeout_ms);

        let node = self
            .registry
            .get_by_ln_node_id(&req.node_id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?
            .ok_or_else(|| Status::not_found("no ember node has this node ID"))?;

        let outcome = self
            .resolver
            .ensure_running(&node, deadline.saturating_duration_since(Instant::now()))
            .await?;
        // A woken node dropped its peer connections when it stopped; a
        // running one may have lost its connection to the swap node, which
        // is why the plugin is asking. Either way, connect it.
        swap_link::until(&self.registry, &self.channels, &node, deadline).await?;
        let _ = self.registry.touch_activity(node.id).await;

        let wake_ms = started.elapsed().as_millis() as u64;
        tracing::info!(
            node_id = %node.id,
            ln_node_id = %hex::encode(&req.node_id),
            ?outcome,
            wake_ms,
            "woke node for an HTLC"
        );
        Ok(Response::new(WakeNodeResponse {
            state: match outcome {
                WakeOutcome::AlreadyRunning => WakeState::AlreadyRunning,
                WakeOutcome::Woken => WakeState::Woken,
            } as i32,
            wake_ms,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_is_capped_at_sixty_seconds() {
        assert_eq!(wait_for(0), MAX_WAKE_WAIT);
        assert_eq!(wait_for(5_000), Duration::from_secs(5));
        assert_eq!(wait_for(60_000), MAX_WAKE_WAIT);
        assert_eq!(wait_for(600_000), MAX_WAKE_WAIT);
    }
}
