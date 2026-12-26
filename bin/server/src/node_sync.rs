// Scheduled catch-up syncs. A stopped node falls one block a minute behind
// (Liquid), and has to replay all of them when it next starts. So at fixed
// times of day (UTC) every stopped node is started, left to reach the chain
// tip, and stopped again unless someone began using it. A fixed number are
// synced at once: as soon as one is done, the next due node takes its slot.
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use domain::registry::{NodeRecord, Registry, SyncDue};
use proto::cln::node_client::NodeClient;
use proto::cln::{GetinfoRequest, GetinfoResponse};
use time::{OffsetDateTime, Time};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tonic::Status;

use crate::channel_cache::ChannelCache;
use crate::config::Config;
use crate::node_resolver::NodeResolver;
use crate::swap_link;

/// How often to look for nodes that are due.
const TICK: Duration = Duration::from_secs(60);
/// How often a syncing node is asked how far it got.
const POLL: Duration = Duration::from_secs(10);
/// Longer than a user's wake timeout: nobody is waiting for this one.
const WAKE_TIMEOUT: Duration = Duration::from_secs(300);
/// Renewed on every poll; must outlast `WAKE_TIMEOUT`.
const LEASE: Duration = Duration::from_secs(600);
/// Give up on a node whose block height hasn't moved for this long. There
/// is no limit on the whole sync: a node far behind can take hours.
const STALL_TIMEOUT: Duration = Duration::from_secs(600);
/// Wait at least this long before trying the same node again.
const RETRY_AFTER: Duration = Duration::from_secs(3600);
const GETINFO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a node stays up once synced: what it found in the blocks may
/// call for a transaction of its own (a penalty, an HTLC claim), which it
/// needs a moment to broadcast.
const SETTLE: Duration = Duration::from_secs(60);

/// The most recent of the daily `times` (UTC) that isn't after `now`.
fn latest(times: &[Time], now: OffsetDateTime) -> Option<OffsetDateTime> {
    times
        .iter()
        .map(|t| {
            let today = now.replace_time(*t);
            if today <= now {
                today
            } else {
                today - time::Duration::DAY
            }
        })
        .max()
}

/// lightningd drops both warnings only once it has processed every block
/// its chain backend has, and the backend itself is up to date.
pub fn is_synced(info: &GetinfoResponse) -> bool {
    info.warning_bitcoind_sync.is_none() && info.warning_lightningd_sync.is_none()
}

pub async fn getinfo(
    channels: &ChannelCache,
    node: &NodeRecord,
) -> Result<GetinfoResponse, Status> {
    tokio::time::timeout(GETINFO_TIMEOUT, async {
        let channel = channels.get_or_connect(&node.grpc_addr).await?;
        let info = NodeClient::new(channel).getinfo(GetinfoRequest {}).await?;
        Ok(info.into_inner())
    })
    .await
    .unwrap_or_else(|_| Err(Status::deadline_exceeded("getinfo timed out")))
}

/// Runs `job` on whatever `claim` hands out, at most `slots` at once, forever.
/// `claim` gets the number of free slots; it's asked again whenever a job
/// ends, and every `tick` in case more work came up meanwhile.
async fn fill_slots<T, C, J>(
    slots: u32,
    tick: Duration,
    claim: impl Fn(u32) -> C,
    job: impl Fn(T) -> J,
) where
    C: Future<Output = Vec<T>>,
    J: Future<Output = ()> + Send + 'static,
{
    let mut ticker = tokio::time::interval(tick);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut running = JoinSet::new();
    loop {
        let free = slots.saturating_sub(running.len() as u32);
        if free > 0 {
            for item in claim(free).await {
                running.spawn(job(item));
            }
        }
        tokio::select! {
            _ = ticker.tick() => {}
            Some(result) = running.join_next() => {
                if let Err(e) = result {
                    tracing::error!(error = %e, "node sync task failed");
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct NodeSync {
    pub registry: Registry,
    pub channels: Arc<ChannelCache>,
    pub resolver: NodeResolver,
}

impl NodeSync {
    pub async fn run(self, config: Arc<Config>) {
        if config.sync_batch_size == 0 {
            tracing::warn!("SYNC_BATCH_SIZE is 0 - stopped nodes are not synced on a schedule");
            return;
        }
        fill_slots(
            config.sync_batch_size,
            TICK,
            |free| self.claim_due(&config, free),
            |node| {
                let this = self.clone();
                async move { this.sync(node).await }
            },
        )
        .await;
    }

    /// Claims up to `limit` nodes that are due for a sync.
    async fn claim_due(&self, config: &Config, limit: u32) -> Vec<NodeRecord> {
        let now = OffsetDateTime::now_utc();
        let (Some(synced_before), Some(inactive_synced_before)) = (
            latest(&config.sync_times, now),
            latest(&config.sync_inactive_times, now),
        ) else {
            return Vec::new();
        };
        let due = SyncDue {
            synced_before,
            inactive_since: now - config.sync_inactive_after,
            inactive_synced_before,
            attempted_before: now - RETRY_AFTER,
        };
        self.registry
            .claim_due_syncs(&due, i64::from(limit), LEASE)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "node sync: failed to query due nodes");
                Vec::new()
            })
    }

    async fn sync(&self, node: NodeRecord) {
        let started = Instant::now();
        tracing::info!(node_id = %node.id, "syncing stopped node");
        let result = match self.resolver.wake_for_sync(&node, WAKE_TIMEOUT).await {
            Ok(_) => {
                // Reconnect to the swap service, so channels are
                // re-established while the node is up.
                swap_link::spawn_with_retries(
                    self.registry.clone(),
                    self.channels.clone(),
                    node.clone(),
                );
                self.wait_synced(&node).await
            }
            Err(e) => Err(e),
        };
        let elapsed_s = started.elapsed().as_secs();
        let (outcome, saved) = match result {
            Ok(height) => {
                tracing::info!(node_id = %node.id, height, elapsed_s, "node is synced");
                tokio::time::sleep(SETTLE).await;
                ("ok", self.registry.mark_synced(node.id).await)
            }
            Err(e) => {
                tracing::warn!(node_id = %node.id, error = %e, elapsed_s, "node sync failed");
                ("failed", self.registry.release_sync(node.id).await)
            }
        };
        metrics::counter!("ember_node_syncs_total", "outcome" => outcome).increment(1);
        if let Err(e) = saved {
            tracing::warn!(node_id = %node.id, error = %e, "recording node sync");
        }
        // Synced or not, it was started only for this. If someone is using
        // it by now, it's the idle reaper's to stop.
        match self.resolver.stop_if_unused(&node).await {
            Ok(true) => tracing::info!(node_id = %node.id, "stopped node after sync"),
            Ok(false) => tracing::info!(node_id = %node.id, "node is in use, left running"),
            Err(e) => {
                tracing::warn!(node_id = %node.id, error = %e, "failed to stop node after sync");
            }
        }
    }

    /// Polls `node` until it reaches the chain tip; returns its height.
    async fn wait_synced(&self, node: &NodeRecord) -> Result<u32, Status> {
        let mut height = 0;
        let mut progress_at = Instant::now();
        loop {
            match getinfo(&self.channels, node).await {
                Ok(info) if is_synced(&info) => return Ok(info.blockheight),
                Ok(info) => {
                    if info.blockheight > height {
                        height = info.blockheight;
                        progress_at = Instant::now();
                    }
                }
                Err(e) => {
                    tracing::debug!(node_id = %node.id, error = %e, "node sync: getinfo failed");
                    self.channels.evict(&node.grpc_addr);
                }
            }
            if progress_at.elapsed() >= STALL_TIMEOUT {
                return Err(Status::deadline_exceeded(format!(
                    "no progress past block {height}"
                )));
            }
            if let Err(e) = self.registry.extend_sync(node.id, LEASE).await {
                tracing::warn!(node_id = %node.id, error = %e, "extending node sync lease");
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_only_without_either_warning() {
        let info = GetinfoResponse::default();
        assert!(is_synced(&info));
        assert!(!is_synced(&GetinfoResponse {
            warning_lightningd_sync: Some("Still loading".into()),
            ..info.clone()
        }));
        assert!(!is_synced(&GetinfoResponse {
            warning_bitcoind_sync: Some("Not up-to-date".into()),
            ..info
        }));
    }

    #[tokio::test]
    async fn a_finished_job_frees_its_slot_for_the_next_one() {
        use std::collections::VecDeque;
        use std::sync::Mutex;
        use tokio::sync::{mpsc, oneshot};

        // Each job reports its number once started, then runs until told to
        // finish (or panic, if its sender is dropped).
        let (mut finish, jobs): (Vec<_>, VecDeque<_>) = (0..4)
            .map(|n| {
                let (tx, rx) = oneshot::channel::<()>();
                (Some(tx), (n, rx))
            })
            .unzip();
        let jobs = Arc::new(Mutex::new(jobs));
        let (started_tx, mut started) = mpsc::unbounded_channel();
        // A tick far longer than the test: only a job ending can refill.
        let pool = tokio::spawn(fill_slots(
            2,
            Duration::from_secs(3600),
            move |free| {
                let mut jobs = jobs.lock().unwrap();
                let n = jobs.len().min(free as usize);
                std::future::ready(jobs.drain(..n).collect())
            },
            move |(n, rx): (i32, oneshot::Receiver<()>)| {
                let started = started_tx.clone();
                async move {
                    started.send(n).unwrap();
                    rx.await.unwrap();
                }
            },
        ));
        let mut next = async || {
            tokio::time::timeout(Duration::from_secs(5), started.recv())
                .await
                .expect("no job started")
                .unwrap()
        };

        let mut first = [next().await, next().await];
        first.sort();
        assert_eq!(first, [0, 1]);
        // Job 0 never finishes, and holds up nobody.
        finish[1].take().unwrap().send(()).unwrap();
        assert_eq!(next().await, 2);
        // A job that panics gives its slot back too.
        drop(finish[2].take());
        assert_eq!(next().await, 3);
        assert!(!finish[0].as_ref().unwrap().is_closed());
        pool.abort();
    }

    #[tokio::test]
    async fn never_runs_more_jobs_than_slots() {
        use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

        let (left, now, most) = (AtomicU32::new(20), AtomicU32::new(0), AtomicU32::new(0));
        let counts = Arc::new((left, now, most));
        let (claims, jobs) = (counts.clone(), counts.clone());
        let pool = tokio::spawn(fill_slots(
            3,
            Duration::from_millis(1),
            move |free| {
                let n = claims.0.load(SeqCst).min(free);
                claims.0.fetch_sub(n, SeqCst);
                std::future::ready(vec![(); n as usize])
            },
            move |()| {
                let counts = jobs.clone();
                async move {
                    let now = counts.1.fetch_add(1, SeqCst) + 1;
                    counts.2.fetch_max(now, SeqCst);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    counts.1.fetch_sub(1, SeqCst);
                }
            },
        ));
        tokio::time::timeout(Duration::from_secs(5), async {
            while counts.0.load(SeqCst) > 0 || counts.1.load(SeqCst) > 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("jobs left over");
        assert_eq!(counts.2.load(SeqCst), 3);
        pool.abort();
    }

    #[test]
    fn lease_outlasts_the_wake() {
        assert!(LEASE > WAKE_TIMEOUT + POLL + GETINFO_TIMEOUT);
        assert!(LEASE > SETTLE + POLL + GETINFO_TIMEOUT);
    }

    #[test]
    fn latest_picks_the_last_scheduled_time() {
        let at = |h: i64| OffsetDateTime::UNIX_EPOCH + time::Duration::hours(h);
        let noon = Time::from_hms(12, 0, 0).unwrap();
        let both = [Time::MIDNIGHT, noon];
        assert_eq!(latest(&both, at(24)), Some(at(24)));
        assert_eq!(latest(&both, at(35)), Some(at(24)));
        assert_eq!(latest(&both, at(36)), Some(at(36)));
        assert_eq!(latest(&[Time::MIDNIGHT], at(47)), Some(at(24)));
        // Before today's only time: yesterday's.
        assert_eq!(latest(&[noon], at(30)), Some(at(12)));
        assert_eq!(latest(&[], at(30)), None);
    }
}
