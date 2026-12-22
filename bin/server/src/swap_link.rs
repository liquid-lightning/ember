// Connects a running user node to the swap-service node, and records the
// node's own Lightning node ID the first time it's seen running. Shared by
// NodeInfo's transition to Running (fire-and-forget, `spawn_with_retries`)
// and Wake/WakeNode (awaited until the caller's deadline, `until`), so a
// node coming back up is reconnected the same way whichever path woke it.
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::registry::{NodeRecord, Registry};
use proto::cln::node_client::NodeClient;
use proto::cln::{ConnectRequest, GetinfoRequest};
use tonic::Status;

use crate::channel_cache::ChannelCache;

/// `spawn_with_retries`: 2s, 4s, 8s, 15s, 15s... - about 1.5 minutes in
/// all, enough to cover lightningd finishing its own startup.
const BACKGROUND_ATTEMPTS: u32 = 8;
const BACKGROUND_FIRST_RETRY: Duration = Duration::from_secs(2);
const BACKGROUND_MAX_RETRY: Duration = Duration::from_secs(15);

/// `until`: a short, fixed retry step. Someone's payment is waiting.
const DEADLINE_RETRY: Duration = Duration::from_millis(500);

/// One attempt: records the node's Lightning node ID if the registry has
/// none yet, then connects it to the swap service. Ok without connecting
/// when `ember-cli set-swap-service` was never run.
pub async fn link_once(
    registry: &Registry,
    channels: &ChannelCache,
    node: &NodeRecord,
) -> Result<(), Status> {
    let channel = channels.get_or_connect(&node.grpc_addr).await?;
    let mut client = NodeClient::new(channel);

    if node.ln_node_id.is_none() {
        let info = client.getinfo(GetinfoRequest {}).await?.into_inner();
        registry
            .set_ln_node_id(node.id, &info.id)
            .await
            .map_err(|e| Status::internal(format!("recording ln_node_id: {e}")))?;
        tracing::info!(node_id = %node.id, ln_node_id = %hex::encode(&info.id), "recorded Lightning node ID");
    }

    let Some((swap_id, addr)) = registry
        .swap_service()
        .await
        .map_err(|e| Status::internal(format!("reading swap service config: {e}")))?
    else {
        return Ok(());
    };
    let (host, port) = addr
        .rsplit_once(':')
        .and_then(|(h, p)| p.parse::<u32>().ok().map(|p| (h.to_string(), p)))
        .ok_or_else(|| {
            Status::failed_precondition(format!("swap service addr {addr} must be host:port"))
        })?;
    client
        .connect_peer(ConnectRequest {
            id: swap_id,
            host: Some(host),
            port: Some(port),
        })
        .await?;
    Ok(())
}

/// Retries `link_once` in the background with backoff. "Running" means the
/// pod's gRPC port is up, but lightningd can still be finishing startup, and
/// one failed attempt would leave the node unconnected until its next wake.
pub fn spawn_with_retries(registry: Registry, channels: Arc<ChannelCache>, node: NodeRecord) {
    tokio::spawn(async move {
        let mut delay = BACKGROUND_FIRST_RETRY;
        for attempt in 1..=BACKGROUND_ATTEMPTS {
            match link_once(&registry, &channels, &node).await {
                Ok(()) => return,
                Err(e) if attempt < BACKGROUND_ATTEMPTS => {
                    tracing::debug!(error = %e, node_id = %node.id, attempt, "swap service connect failed, retrying");
                    channels.evict(&node.grpc_addr);
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(BACKGROUND_MAX_RETRY);
                }
                Err(e) => {
                    tracing::warn!(error = %e, node_id = %node.id, "connecting node to swap service");
                }
            }
        }
    });
}

/// Retries `link_once` every half second until it works or `deadline`
/// passes; the last error on timeout.
pub async fn until(
    registry: &Registry,
    channels: &ChannelCache,
    node: &NodeRecord,
    deadline: Instant,
) -> Result<(), Status> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Status::deadline_exceeded(
                "node did not connect to the swap service in time",
            ));
        }
        match tokio::time::timeout(remaining, link_once(registry, channels, node)).await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) => {
                tracing::debug!(error = %e, node_id = %node.id, "swap service connect failed, retrying");
                channels.evict(&node.grpc_addr);
                let remaining = deadline.saturating_duration_since(Instant::now());
                tokio::time::sleep(DEADLINE_RETRY.min(remaining)).await;
            }
            Err(_) => {
                return Err(Status::deadline_exceeded(
                    "node did not connect to the swap service in time",
                ))
            }
        }
    }
}
