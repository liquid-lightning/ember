use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ca::{CertError, CertificateAuthority};

#[derive(Debug, thiserror::Error)]
pub enum LoadCaError {
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error(transparent)]
    Cert(#[from] CertError),
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct NodeRecord {
    pub id: Uuid,
    pub user_id: String,
    pub namespace: String,
    pub phase: String,
    pub grpc_addr: String,
    pub cert_secret_ref: String,
    /// Compressed secp256k1 pubkey proven at registration/recovery time
    /// (see `domain::auth`); `Recover` looks a node up by this. `None` only
    /// for rows inserted before this column existed.
    pub auth_pubkey: Option<Vec<u8>>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    /// Last time a proxied CLN RPC touched this node (see
    /// `touch_activity`) — what the idle reaper scales down against.
    pub last_active_at: OffsetDateTime,
    /// The node's Lightning node ID, from its own `getinfo` (migration
    /// 0010). `None` until it has been recorded once the node ran.
    pub ln_node_id: Option<Vec<u8>>,
}

/// One quotable pair every node's pricetiers-plugin serves (see migrations
/// 0007 and 0009), keyed by (from_asset, to_asset). Same shape as the
/// plugin's own `pricetiers-pair` option: `rate_ppm` msat of `from_asset`
/// per 1_000_000 msat of `to_asset`, plus a flat `fee_base_msat` of
/// `from_asset` per swap.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow, serde::Serialize)]
pub struct PricePair {
    pub from_asset: String,
    pub to_asset: String,
    pub rate_ppm: i64,
    pub fee_base_msat: i64,
}

impl PricePair {
    /// The opposite direction at the same price: paying `to_asset` for
    /// `from_asset`. rate_ppm becomes 1e12 / rate_ppm, and the flat fee is
    /// converted into the other asset at that price. Both round up, i.e.
    /// in the swap provider's favour - a reverse rate of 16 ppm, say, can't
    /// say "15.5". `None` for a rate that isn't positive, or a result that
    /// doesn't fit.
    pub fn reverse(&self) -> Option<PricePair> {
        let rate = i128::from(self.rate_ppm);
        if rate <= 0 || self.fee_base_msat < 0 {
            return None;
        }
        let div_ceil = |n: i128| (n + rate - 1) / rate;
        Some(PricePair {
            from_asset: self.to_asset.clone(),
            to_asset: self.from_asset.clone(),
            rate_ppm: i64::try_from(div_ceil(1_000_000_000_000)).ok()?,
            fee_base_msat: i64::try_from(div_ceil(i128::from(self.fee_base_msat) * 1_000_000))
                .ok()?,
        })
    }
}

/// One asset's testnet faucet (`faucet_assets`).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct FaucetAsset {
    /// "lbtc" or an issued asset id.
    pub asset: String,
    /// What one claim pays out, in the asset's base units. Unused for
    /// "lbtc" (liquidtestnet.com sends its own fixed amount).
    pub amount_base_units: i64,
    /// How long a node waits between two claims of this asset.
    pub interval_secs: i64,
}

/// Outcome of [`Registry::reserve_faucet_claim`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaucetReservation {
    /// The claim is recorded; `previous` is what to put back
    /// ([`Registry::restore_faucet_claim`]) if paying it out fails.
    Reserved { previous: Option<i64> },
    /// Still cooling down: the next claim is allowed at this unix time.
    TooSoon { next_claim_at: i64 },
}

/// Which stopped nodes are due for a catch-up sync (`claim_due_syncs`).
#[derive(Debug, Clone, Copy)]
pub struct SyncDue {
    /// Nodes last synced before this are due: the latest scheduled sync.
    pub synced_before: OffsetDateTime,
    /// A node not used since this is due by `inactive_synced_before`
    /// instead.
    pub inactive_since: OffsetDateTime,
    pub inactive_synced_before: OffsetDateTime,
    /// Leave out nodes whose last attempt is more recent than this.
    pub attempted_before: OffsetDateTime,
}

pub struct NewNode<'a> {
    pub id: Uuid,
    pub user_id: &'a str,
    pub namespace: &'a str,
    pub phase: &'a str,
    pub grpc_addr: &'a str,
    pub cert_secret_ref: &'a str,
    pub auth_pubkey: &'a [u8],
}

#[derive(Clone)]
pub struct Registry {
    pool: PgPool,
}

impl Registry {
    pub async fn connect(database_url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPool::connect(database_url).await?;
        Ok(Self { pool })
    }

    /// Runs every `.sql` file under `migrations/` that hasn't already been
    /// applied, tracked in sqlx's own `_sqlx_migrations` table. Safe to call
    /// on every boot, from any number of concurrent `ember-server`
    /// replicas — sqlx's Postgres migrator takes its own advisory lock for
    /// the duration, same guarantee the old hand-rolled lock gave, just
    /// built in.
    pub async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        sqlx::migrate!().run(&self.pool).await
    }

    /// Returns ember's CA, generating and persisting one on first run.
    /// Safe to call concurrently: a losing `INSERT` on the singleton
    /// row just falls through to re-reading the winner's row.
    pub async fn load_or_create_ca(&self) -> Result<CertificateAuthority, LoadCaError> {
        if let Some(ca) = self.read_ca().await? {
            return Ok(ca);
        }

        let ca = CertificateAuthority::generate()?;
        sqlx::query(
            "INSERT INTO ca (ca_cert_pem, ca_key_pem) VALUES ($1, $2) ON CONFLICT (id) DO NOTHING",
        )
        .bind(ca.ca_cert_pem())
        .bind(ca.ca_key_pem())
        .execute(&self.pool)
        .await?;

        Ok(self
            .read_ca()
            .await?
            .expect("a row now exists, ours or a concurrent winner's"))
    }

    async fn read_ca(&self) -> Result<Option<CertificateAuthority>, sqlx::Error> {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT ca_cert_pem, ca_key_pem FROM ca LIMIT 1")
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(cert, key)| CertificateAuthority::from_pem(cert, key)))
    }

    pub async fn insert(&self, node: NewNode<'_>) -> Result<NodeRecord, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>(
            r#"
            INSERT INTO nodes (id, user_id, namespace, phase, grpc_addr, cert_secret_ref, auth_pubkey, last_active_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, now())
            RETURNING *
            "#,
        )
        .bind(node.id)
        .bind(node.user_id)
        .bind(node.namespace)
        .bind(node.phase)
        .bind(node.grpc_addr)
        .bind(node.cert_secret_ref)
        .bind(node.auth_pubkey)
        .fetch_one(&self.pool)
        .await
    }

    pub async fn get(&self, id: Uuid) -> Result<Option<NodeRecord>, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>("SELECT * FROM nodes WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Looks a node up by the auth pubkey proven at its registration — how
    /// `Recover` finds the existing node to reattach to instead of
    /// provisioning a disjoint new one.
    pub async fn get_by_auth_pubkey(
        &self,
        auth_pubkey: &[u8],
    ) -> Result<Option<NodeRecord>, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>("SELECT * FROM nodes WHERE auth_pubkey = $1")
            .bind(auth_pubkey)
            .fetch_optional(&self.pool)
            .await
    }

    /// Looks a node up by its Lightning node ID — how `Wake/WakeNode` finds
    /// the node an HTLC on the swap node is waiting for.
    pub async fn get_by_ln_node_id(
        &self,
        ln_node_id: &[u8],
    ) -> Result<Option<NodeRecord>, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>("SELECT * FROM nodes WHERE ln_node_id = $1")
            .bind(ln_node_id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Records the node's Lightning node ID, as its own `getinfo` reports it.
    pub async fn set_ln_node_id(&self, id: Uuid, ln_node_id: &[u8]) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE nodes SET ln_node_id = $1, updated_at = now() WHERE id = $2")
            .bind(ln_node_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_phase(&self, id: Uuid, phase: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE nodes SET phase = $1, updated_at = now() WHERE id = $2")
            .bind(phase)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM nodes WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Bumps `last_active_at` to now, restarting the idle-shutdown clock.
    /// Called on every proxied CLN RPC (see `NodeResolver::resolve`), when a
    /// node is woken, and by `GetNodeInfo` while the node is starting.
    /// `GetNodeInfo` for a node already up, and `ListNodes`, don't count.
    pub async fn touch_activity(&self, id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE nodes SET last_active_at = now() WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Nodes whose last activity predates `cutoff` — what the idle reaper
    /// scales to 0. Includes `provisioning` ones: a node only becomes
    /// `running` here when its app asks about it again, so one whose app was
    /// closed while it started would otherwise stay up for good. Leaves out
    /// nodes in the middle of a catch-up sync.
    pub async fn list_idle_since(
        &self,
        cutoff: OffsetDateTime,
    ) -> Result<Vec<NodeRecord>, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>(
            "SELECT * FROM nodes WHERE phase IN ('running', 'provisioning') AND last_active_at < $1
             AND (sync_until IS NULL OR sync_until < now())",
        )
        .bind(cutoff)
        .fetch_all(&self.pool)
        .await
    }

    /// Picks the `limit` stopped nodes most overdue for a catch-up sync and
    /// leases them to the caller for `lease`. Two ember-server replicas
    /// never get the same node.
    pub async fn claim_due_syncs(
        &self,
        due: &SyncDue,
        limit: i64,
        lease: std::time::Duration,
    ) -> Result<Vec<NodeRecord>, sqlx::Error> {
        sqlx::query_as::<_, NodeRecord>(
            "WITH due AS MATERIALIZED (
                 SELECT id FROM nodes
                 WHERE phase = 'stopped'
                   AND last_synced_at < CASE WHEN last_active_at < $2 THEN $3 ELSE $1 END
                   AND (sync_attempted_at IS NULL OR sync_attempted_at < $4)
                   AND (sync_until IS NULL OR sync_until < now())
                 ORDER BY last_synced_at
                 LIMIT $5
                 FOR UPDATE SKIP LOCKED
             )
             UPDATE nodes
             SET sync_attempted_at = now(), sync_until = now() + make_interval(secs => $6)
             FROM due WHERE nodes.id = due.id
             RETURNING nodes.*",
        )
        .bind(due.synced_before)
        .bind(due.inactive_since)
        .bind(due.inactive_synced_before)
        .bind(due.attempted_before)
        .bind(limit)
        .bind(lease.as_secs_f64())
        .fetch_all(&self.pool)
        .await
    }

    /// Records the node as stopped, unless it was used after
    /// `last_active_at`. Returns whether it did.
    pub async fn set_stopped_if_unused(
        &self,
        id: Uuid,
        last_active_at: OffsetDateTime,
    ) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE nodes SET phase = 'stopped', updated_at = now()
             WHERE id = $1 AND last_active_at = $2",
        )
        .bind(id)
        .bind(last_active_at)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Renews the lease `claim_due_syncs` gave, while the sync goes on.
    pub async fn extend_sync(
        &self,
        id: Uuid,
        lease: std::time::Duration,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE nodes SET sync_until = now() + make_interval(secs => $2) WHERE id = $1",
        )
        .bind(id)
        .bind(lease.as_secs_f64())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Records that the node is at the chain tip now, ending any lease.
    pub async fn mark_synced(&self, id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE nodes SET last_synced_at = now(), sync_until = NULL WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Ends the lease of a sync that didn't finish.
    pub async fn release_sync(&self, id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE nodes SET sync_until = NULL WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Idle-shutdown threshold, read fresh by the idle reaper every tick so
    /// a change via `ember-cli set-idle-timeout` takes effect without
    /// restarting ember-server. Defaults to 900s (15 min) on first read
    /// against a fresh database.
    pub async fn idle_timeout(&self) -> Result<std::time::Duration, sqlx::Error> {
        if let Some(secs) = self.read_idle_timeout_secs().await? {
            return Ok(std::time::Duration::from_secs(secs as u64));
        }
        sqlx::query(
            "INSERT INTO settings (idle_timeout_secs) VALUES (900) ON CONFLICT (id) DO NOTHING",
        )
        .execute(&self.pool)
        .await?;
        let secs = self
            .read_idle_timeout_secs()
            .await?
            .expect("a row now exists, ours or a concurrent winner's");
        Ok(std::time::Duration::from_secs(secs as u64))
    }

    async fn read_idle_timeout_secs(&self) -> Result<Option<i32>, sqlx::Error> {
        sqlx::query_scalar("SELECT idle_timeout_secs FROM settings LIMIT 1")
            .fetch_optional(&self.pool)
            .await
    }

    /// What `ember-cli set-idle-timeout <seconds>` calls.
    pub async fn set_idle_timeout(&self, secs: i32) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO settings (id, idle_timeout_secs) VALUES (true, $1)
             ON CONFLICT (id) DO UPDATE SET idle_timeout_secs = $1",
        )
        .bind(secs)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Cap on how many nodes can exist at once (any phase - a provisioning
    /// or idle-stopped node still holds a PVC/StatefulSet), read fresh by
    /// `provision_node` on every `Register` so a change via `ember-cli
    /// set-max-nodes` takes effect immediately. Defaults to 20 on first
    /// read against a fresh database.
    pub async fn max_nodes(&self) -> Result<i32, sqlx::Error> {
        if let Some(max) = self.read_max_nodes().await? {
            return Ok(max);
        }
        sqlx::query("INSERT INTO settings (max_nodes) VALUES (20) ON CONFLICT (id) DO NOTHING")
            .execute(&self.pool)
            .await?;
        Ok(self
            .read_max_nodes()
            .await?
            .expect("a row now exists, ours or a concurrent winner's"))
    }

    async fn read_max_nodes(&self) -> Result<Option<i32>, sqlx::Error> {
        sqlx::query_scalar("SELECT max_nodes FROM settings LIMIT 1")
            .fetch_optional(&self.pool)
            .await
    }

    /// What `ember-cli set-max-nodes <count>` calls.
    pub async fn set_max_nodes(&self, max: i32) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO settings (id, max_nodes) VALUES (true, $1)
             ON CONFLICT (id) DO UPDATE SET max_nodes = $1",
        )
        .bind(max)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The shared swap-service node's id + address, if `ember-cli
    /// set-swap-service` has ever set one. `None` (the default - an
    /// unconfigured deployment) when either half is unset, since a bare
    /// node id or bare address alone is useless to
    /// `connect_to_swap_service`.
    pub async fn swap_service(&self) -> Result<Option<(String, String)>, sqlx::Error> {
        let row: Option<(Option<String>, Option<String>)> =
            sqlx::query_as("SELECT swap_service_node_id, swap_service_addr FROM settings LIMIT 1")
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.and_then(|(node_id, addr)| node_id.zip(addr)))
    }

    /// What `ember-cli set-swap-service` calls. Either argument `None`
    /// clears that half back to unconfigured.
    pub async fn set_swap_service(
        &self,
        node_id: Option<String>,
        addr: Option<String>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO settings (id, swap_service_node_id, swap_service_addr) VALUES (true, $1, $2)
             ON CONFLICT (id) DO UPDATE SET swap_service_node_id = $1, swap_service_addr = $2",
        )
        .bind(node_id)
        .bind(addr)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_price_pairs(&self) -> Result<Vec<PricePair>, sqlx::Error> {
        sqlx::query_as(
            "SELECT from_asset, to_asset, rate_ppm, fee_base_msat FROM price_pairs
             ORDER BY to_asset, from_asset",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Sets (or replaces) one pair, keyed by (from_asset, to_asset).
    pub async fn set_price_pair(&self, pair: &PricePair) -> Result<(), sqlx::Error> {
        self.set_price_pairs(std::slice::from_ref(pair)).await
    }

    /// What `ember-cli set-price-pair` calls: sets (or replaces) every pair
    /// in one transaction, so a pair and its reverse never disagree - every
    /// node's pricetiers-plugin polls the table and could otherwise catch
    /// it half-written.
    pub async fn set_price_pairs(&self, pairs: &[PricePair]) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        for pair in pairs {
            sqlx::query(
                "INSERT INTO price_pairs (from_asset, to_asset, rate_ppm, fee_base_msat)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (from_asset, to_asset) DO UPDATE
                 SET rate_ppm = $3, fee_base_msat = $4",
            )
            .bind(&pair.from_asset)
            .bind(&pair.to_asset)
            .bind(pair.rate_ppm)
            .bind(pair.fee_base_msat)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await
    }

    /// What `ember-cli delete-price-pair` calls. Returns whether a pair existed.
    pub async fn delete_price_pair(
        &self,
        from_asset: &str,
        to_asset: &str,
    ) -> Result<bool, sqlx::Error> {
        let res = sqlx::query("DELETE FROM price_pairs WHERE from_asset = $1 AND to_asset = $2")
            .bind(from_asset)
            .bind(to_asset)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn faucet_asset(&self, asset: &str) -> Result<Option<FaucetAsset>, sqlx::Error> {
        sqlx::query_as(
            "SELECT asset, amount_base_units, interval_secs FROM faucet_assets WHERE asset = $1",
        )
        .bind(asset)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn list_faucet_assets(&self) -> Result<Vec<FaucetAsset>, sqlx::Error> {
        sqlx::query_as(
            "SELECT asset, amount_base_units, interval_secs FROM faucet_assets ORDER BY asset",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// What `ember-cli set-faucet` calls. Replaces the asset's existing
    /// settings.
    pub async fn set_faucet_asset(&self, faucet: &FaucetAsset) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO faucet_assets (asset, amount_base_units, interval_secs) VALUES ($1, $2, $3)
             ON CONFLICT (asset) DO UPDATE SET amount_base_units = $2, interval_secs = $3",
        )
        .bind(&faucet.asset)
        .bind(faucet.amount_base_units)
        .bind(faucet.interval_secs)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// What `ember-cli delete-faucet` calls. Returns whether it existed.
    pub async fn delete_faucet_asset(&self, asset: &str) -> Result<bool, sqlx::Error> {
        let res = sqlx::query("DELETE FROM faucet_assets WHERE asset = $1")
            .bind(asset)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn list_faucet_exempt(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT node_id FROM faucet_exempt_nodes ORDER BY node_id")
            .fetch_all(&self.pool)
            .await
    }

    /// What `ember-cli add-faucet-exempt` calls. Returns whether it was new.
    pub async fn add_faucet_exempt(&self, node_id: &str) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "INSERT INTO faucet_exempt_nodes (node_id) VALUES ($1) ON CONFLICT DO NOTHING",
        )
        .bind(node_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// What `ember-cli remove-faucet-exempt` calls. Returns whether it existed.
    pub async fn remove_faucet_exempt(&self, node_id: &str) -> Result<bool, sqlx::Error> {
        let res = sqlx::query("DELETE FROM faucet_exempt_nodes WHERE node_id = $1")
            .bind(node_id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Unix time a node last claimed `asset`, if ever.
    pub async fn last_faucet_claim(
        &self,
        node_id: &str,
        asset: &str,
    ) -> Result<Option<i64>, sqlx::Error> {
        sqlx::query_scalar("SELECT claimed_at FROM faucet_claims WHERE node_id = $1 AND asset = $2")
            .bind(node_id)
            .bind(asset)
            .fetch_optional(&self.pool)
            .await
    }

    /// Records a claim at `now` unless the node's last one is less than
    /// `interval_secs` old (`exempt` skips that check). One statement, so
    /// two concurrent claims can't both get through.
    pub async fn reserve_faucet_claim(
        &self,
        node_id: &str,
        asset: &str,
        now: i64,
        interval_secs: i64,
        exempt: bool,
    ) -> Result<FaucetReservation, sqlx::Error> {
        let reserved: Option<(Option<i64>,)> = sqlx::query_as(
            "WITH prev AS (SELECT claimed_at FROM faucet_claims WHERE node_id = $1 AND asset = $2)
             INSERT INTO faucet_claims (node_id, asset, claimed_at) VALUES ($1, $2, $3)
             ON CONFLICT (node_id, asset) DO UPDATE SET claimed_at = EXCLUDED.claimed_at
                 WHERE $5 OR faucet_claims.claimed_at + $4 <= EXCLUDED.claimed_at
             RETURNING (SELECT claimed_at FROM prev)",
        )
        .bind(node_id)
        .bind(asset)
        .bind(now)
        .bind(interval_secs)
        .bind(exempt)
        .fetch_optional(&self.pool)
        .await?;
        if let Some((previous,)) = reserved {
            return Ok(FaucetReservation::Reserved { previous });
        }
        let last = self.last_faucet_claim(node_id, asset).await?.unwrap_or(now);
        Ok(FaucetReservation::TooSoon {
            next_claim_at: last + interval_secs,
        })
    }

    /// Undoes [`Self::reserve_faucet_claim`] after a failed payout: back to
    /// the previous claim time, or no claim at all.
    pub async fn restore_faucet_claim(
        &self,
        node_id: &str,
        asset: &str,
        previous: Option<i64>,
    ) -> Result<(), sqlx::Error> {
        match previous {
            Some(at) => {
                sqlx::query(
                    "UPDATE faucet_claims SET claimed_at = $3 WHERE node_id = $1 AND asset = $2",
                )
                .bind(node_id)
                .bind(asset)
                .bind(at)
                .execute(&self.pool)
                .await?
            }
            None => {
                sqlx::query("DELETE FROM faucet_claims WHERE node_id = $1 AND asset = $2")
                    .bind(node_id)
                    .bind(asset)
                    .execute(&self.pool)
                    .await?
            }
        };
        Ok(())
    }

    /// Total nodes currently provisioned, any phase - what `max_nodes` caps.
    pub async fn count_nodes(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT COUNT(*) FROM nodes")
            .fetch_one(&self.pool)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_database_url() -> Option<String> {
        std::env::var("EMBER_TEST_DATABASE_URL").ok()
    }

    #[tokio::test]
    async fn insert_get_list_set_phase_and_delete_round_trip() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let id = Uuid::new_v4();
        let auth_pubkey = [0x02u8; 33];
        let inserted = registry
            .insert(NewNode {
                id,
                user_id: "user-1",
                namespace: "ember-nodes",
                phase: "provisioning",
                grpc_addr: "cln-demo.ember-nodes.svc.cluster.local:19736",
                cert_secret_ref: "cln-demo-certs",
                auth_pubkey: &auth_pubkey,
            })
            .await
            .unwrap();
        assert_eq!(inserted.id, id);
        assert_eq!(inserted.phase, "provisioning");

        let fetched = registry.get(id).await.unwrap().expect("must exist");
        assert_eq!(fetched.user_id, "user-1");

        let by_pubkey = registry
            .get_by_auth_pubkey(&auth_pubkey)
            .await
            .unwrap()
            .expect("must be found by auth_pubkey");
        assert_eq!(by_pubkey.id, id);

        registry.set_phase(id, "running").await.unwrap();
        let updated = registry.get(id).await.unwrap().unwrap();
        assert_eq!(updated.phase, "running");

        assert!(updated.ln_node_id.is_none());
        let ln_node_id = [0x02u8; 33];
        registry.set_ln_node_id(id, &ln_node_id).await.unwrap();
        let by_ln = registry
            .get_by_ln_node_id(&ln_node_id)
            .await
            .unwrap()
            .expect("must be found by ln_node_id");
        assert_eq!(by_ln.id, id);

        registry.delete(id).await.unwrap();
        assert!(registry.get(id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn load_or_create_ca_is_stable_across_calls() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let first = registry.load_or_create_ca().await.unwrap();
        let second = registry.load_or_create_ca().await.unwrap();
        assert_eq!(first.ca_cert_pem(), second.ca_cert_pem());
        assert_eq!(first.ca_key_pem(), second.ca_key_pem());
    }

    #[tokio::test]
    async fn touch_activity_updates_last_active_at() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let id = Uuid::new_v4();
        let inserted = registry
            .insert(NewNode {
                id,
                user_id: "user-activity",
                namespace: "ember-nodes",
                phase: "running",
                grpc_addr: "cln-activity.ember-nodes.svc.cluster.local:19736",
                cert_secret_ref: "cln-activity-certs",
                auth_pubkey: &[0x03u8; 33],
            })
            .await
            .unwrap();

        registry.touch_activity(id).await.unwrap();
        let touched = registry.get(id).await.unwrap().unwrap();
        assert!(touched.last_active_at >= inserted.last_active_at);

        registry.delete(id).await.unwrap();
    }

    #[tokio::test]
    async fn list_idle_since_returns_started_nodes_past_cutoff() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        // (phase, hours since last use, idle)
        let cases = [
            ("running", 1, true),
            ("running", 0, false),
            // Its app was closed before the node was up.
            ("provisioning", 1, true),
            ("provisioning", 0, false),
            ("stopped", 1, false),
            ("failed", 1, false),
        ];
        let mut nodes = Vec::new();
        for (i, (phase, hours, idle)) in cases.into_iter().enumerate() {
            let id = Uuid::new_v4();
            let mut auth_pubkey = [0x04u8; 33];
            auth_pubkey[1..17].copy_from_slice(id.as_bytes());
            registry
                .insert(NewNode {
                    id,
                    user_id: "user-idle",
                    namespace: "ember-nodes",
                    phase,
                    grpc_addr: "cln-idle.ember-nodes.svc.cluster.local:19736",
                    cert_secret_ref: "cln-idle-certs",
                    auth_pubkey: &auth_pubkey,
                })
                .await
                .unwrap();
            // No public setter exists for an arbitrary timestamp, so reach
            // into the row directly for this test's purposes only.
            sqlx::query(
                "UPDATE nodes SET last_active_at = now() - make_interval(hours => $2) WHERE id = $1",
            )
            .bind(id)
            .bind(hours)
            .execute(&registry.pool)
            .await
            .unwrap();
            nodes.push((id, i, idle));
        }

        let cutoff = OffsetDateTime::now_utc() - std::time::Duration::from_secs(60);
        let listed = registry.list_idle_since(cutoff).await.unwrap();
        for (id, i, idle) in nodes {
            assert_eq!(listed.iter().any(|n| n.id == id), idle, "{:?}", cases[i]);
            registry.delete(id).await.unwrap();
        }
    }

    #[tokio::test]
    async fn stopped_nodes_are_claimed_for_sync_when_due() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let hours = |h: u64| std::time::Duration::from_secs(h * 3600);
        // As if the last sync was scheduled 1h ago, and the last one that
        // unused nodes take part in 13h ago.
        let now = OffsetDateTime::now_utc();
        let due_now = SyncDue {
            synced_before: now - hours(1),
            inactive_since: now - hours(14 * 24),
            inactive_synced_before: now - hours(13),
            attempted_before: now - hours(1),
        };
        // (phase, hours since last sync, days since last use, due)
        let cases = [
            ("stopped", 2, 1, true),
            ("stopped", 0, 1, false),
            ("stopped", 14, 15, true),
            ("stopped", 2, 15, false),
            ("running", 48, 1, false),
        ];
        let mut nodes = Vec::new();
        for (i, (phase, synced_h, used_d, due)) in cases.into_iter().enumerate() {
            let id = Uuid::new_v4();
            registry
                .insert(NewNode {
                    id,
                    user_id: "user-sync",
                    namespace: "ember-nodes",
                    phase,
                    grpc_addr: "cln-sync.ember-nodes.svc.cluster.local:19736",
                    cert_secret_ref: "cln-sync-certs",
                    auth_pubkey: &[0x10 + i as u8; 33],
                })
                .await
                .unwrap();
            sqlx::query(
                "UPDATE nodes SET last_synced_at = now() - make_interval(hours => $2),
                 last_active_at = now() - make_interval(days => $3) WHERE id = $1",
            )
            .bind(id)
            .bind(synced_h)
            .bind(used_d)
            .execute(&registry.pool)
            .await
            .unwrap();
            nodes.push((id, due));
        }

        // Each due node is handed out exactly once, `limit` at a time.
        let mut claimed = Vec::new();
        loop {
            let batch = registry
                .claim_due_syncs(&due_now, 1, hours(1))
                .await
                .unwrap();
            assert!(batch.len() <= 1);
            if batch.is_empty() {
                break;
            }
            claimed.extend(batch.into_iter().map(|n| n.id));
        }
        for (id, due) in &nodes {
            let times = claimed.iter().filter(|c| *c == id).count();
            assert_eq!(times, usize::from(*due), "{id}");
        }

        // The reaper leaves a syncing node alone until the lease ends.
        let id = nodes[0].0;
        registry.set_phase(id, "running").await.unwrap();
        let idle = |list: Vec<NodeRecord>| list.iter().any(|n| n.id == id);
        let cutoff = OffsetDateTime::now_utc() - hours(1);
        assert!(!idle(registry.list_idle_since(cutoff).await.unwrap()));
        registry.extend_sync(id, hours(1)).await.unwrap();
        assert!(!idle(registry.list_idle_since(cutoff).await.unwrap()));
        registry.release_sync(id).await.unwrap();
        assert!(idle(registry.list_idle_since(cutoff).await.unwrap()));

        // A failed attempt is retried only after `retry_after`...
        registry.set_phase(id, "stopped").await.unwrap();
        assert!(registry
            .claim_due_syncs(&due_now, 5, hours(1))
            .await
            .unwrap()
            .is_empty());
        sqlx::query(
            "UPDATE nodes SET sync_attempted_at = now() - interval '2 hours' WHERE id = $1",
        )
        .bind(id)
        .execute(&registry.pool)
        .await
        .unwrap();
        let again = registry
            .claim_due_syncs(&due_now, 5, hours(1))
            .await
            .unwrap();
        assert_eq!(again.iter().map(|n| n.id).collect::<Vec<_>>(), [id]);

        // ...and a finished one not before the next interval.
        registry.mark_synced(id).await.unwrap();
        sqlx::query("UPDATE nodes SET sync_attempted_at = NULL WHERE id = $1")
            .bind(id)
            .execute(&registry.pool)
            .await
            .unwrap();
        assert!(registry
            .claim_due_syncs(&due_now, 5, hours(1))
            .await
            .unwrap()
            .is_empty());

        // Stopped after its sync only if nobody used it since.
        registry.set_phase(id, "running").await.unwrap();
        let before = registry.get(id).await.unwrap().unwrap().last_active_at;
        registry.touch_activity(id).await.unwrap();
        assert!(!registry.set_stopped_if_unused(id, before).await.unwrap());
        let node = registry.get(id).await.unwrap().unwrap();
        assert_eq!(node.phase, "running");
        assert!(registry
            .set_stopped_if_unused(id, node.last_active_at)
            .await
            .unwrap());
        assert_eq!(registry.get(id).await.unwrap().unwrap().phase, "stopped");

        for (id, _) in nodes {
            registry.delete(id).await.unwrap();
        }
    }

    #[tokio::test]
    async fn idle_timeout_defaults_to_900_and_set_idle_timeout_updates_it() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        // Either this is a fresh DB (default applies) or a prior test run
        // already set a value - either way, idle_timeout() must succeed and
        // set_idle_timeout() must be reflected back.
        let _ = registry.idle_timeout().await.unwrap();

        registry.set_idle_timeout(123).await.unwrap();
        assert_eq!(
            registry.idle_timeout().await.unwrap(),
            std::time::Duration::from_secs(123)
        );

        // Restore the documented default so other tests/manual runs against
        // this same database aren't left with a surprising value.
        registry.set_idle_timeout(900).await.unwrap();
    }

    #[tokio::test]
    async fn faucet_claims_cool_down_unless_exempt_and_restore_undoes() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();
        let node = format!("node-{}", Uuid::new_v4());
        let asset = "test-faucet-asset";

        // First claim: nothing before it.
        assert_eq!(
            registry
                .reserve_faucet_claim(&node, asset, 1_000, 60, false)
                .await
                .unwrap(),
            FaucetReservation::Reserved { previous: None }
        );
        // 30s later: still cooling down until 1_060.
        assert_eq!(
            registry
                .reserve_faucet_claim(&node, asset, 1_030, 60, false)
                .await
                .unwrap(),
            FaucetReservation::TooSoon {
                next_claim_at: 1_060
            }
        );
        // Exempt: allowed anyway.
        assert_eq!(
            registry
                .reserve_faucet_claim(&node, asset, 1_031, 60, true)
                .await
                .unwrap(),
            FaucetReservation::Reserved {
                previous: Some(1_000)
            }
        );
        // A failed payout puts the previous claim back.
        registry
            .restore_faucet_claim(&node, asset, Some(1_000))
            .await
            .unwrap();
        assert_eq!(
            registry.last_faucet_claim(&node, asset).await.unwrap(),
            Some(1_000)
        );
        // Once the interval has passed, a claim goes through again.
        assert_eq!(
            registry
                .reserve_faucet_claim(&node, asset, 1_060, 60, false)
                .await
                .unwrap(),
            FaucetReservation::Reserved {
                previous: Some(1_000)
            }
        );
        registry
            .restore_faucet_claim(&node, asset, None)
            .await
            .unwrap();
        assert_eq!(
            registry.last_faucet_claim(&node, asset).await.unwrap(),
            None
        );
    }

    #[test]
    fn price_pair_reverse_inverts_rate_and_converts_fee_rounding_up() {
        let usdt_for_lbtc = PricePair {
            from_asset: "usdt".into(),
            to_asset: "lbtc".into(),
            rate_ppm: 62_500_000_000, // 1 USDT = 1600 sat
            fee_base_msat: 0,
        };
        let lbtc_for_usdt = usdt_for_lbtc.reverse().unwrap();
        assert_eq!(lbtc_for_usdt.from_asset, "lbtc");
        assert_eq!(lbtc_for_usdt.to_asset, "usdt");
        assert_eq!(lbtc_for_usdt.rate_ppm, 16);
        assert_eq!(lbtc_for_usdt.reverse().unwrap(), usdt_for_lbtc);

        // 1 USDT = 1550 sat: 15.5 ppm can't be said, so 16 (provider's favour).
        let p = PricePair {
            rate_ppm: 64_516_129_033,
            fee_base_msat: 1_000_000,
            ..usdt_for_lbtc
        };
        let r = p.reverse().unwrap();
        assert_eq!(r.rate_ppm, 16);
        // 1_000_000 msat of USDT is worth 15.5 msat of L-BTC: rounded up.
        assert_eq!(r.fee_base_msat, 16);

        assert!(PricePair {
            rate_ppm: 0,
            ..r.clone()
        }
        .reverse()
        .is_none());
    }

    #[tokio::test]
    async fn price_pairs_keyed_by_both_assets_set_replaces_and_delete_removes() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let to_asset = format!("test-asset-{}", Uuid::new_v4());
        let other_from = format!("test-asset-{}", Uuid::new_v4());
        let mut pair = PricePair {
            from_asset: "lbtc".into(),
            to_asset: to_asset.clone(),
            rate_ppm: 1_000_000,
            fee_base_msat: 0,
        };
        registry.set_price_pair(&pair).await.unwrap();
        pair.rate_ppm = 2_000_000;
        pair.fee_base_msat = 500;
        // Same to_asset from another asset, plus the reverse: all coexist.
        let second = PricePair {
            from_asset: other_from.clone(),
            ..pair.clone()
        };
        let reverse = pair.reverse().unwrap();
        registry
            .set_price_pairs(&[pair.clone(), second.clone(), reverse.clone()])
            .await
            .unwrap();

        let ours: Vec<_> = registry
            .list_price_pairs()
            .await
            .unwrap()
            .into_iter()
            .filter(|p| p.to_asset == to_asset || p.from_asset == to_asset)
            .collect();
        assert_eq!(ours.len(), 3);
        for p in [&pair, &second, &reverse] {
            assert!(ours.contains(p), "missing {p:?}");
        }

        assert!(registry.delete_price_pair("lbtc", &to_asset).await.unwrap());
        assert!(!registry.delete_price_pair("lbtc", &to_asset).await.unwrap());
        assert!(registry
            .delete_price_pair(&other_from, &to_asset)
            .await
            .unwrap());
        assert!(registry.delete_price_pair(&to_asset, "lbtc").await.unwrap());
    }

    #[tokio::test]
    async fn swap_service_defaults_to_none_and_set_swap_service_round_trips_and_clears() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        // Clear first: unlike idle_timeout/max_nodes, None is itself the
        // documented default, and a prior test run may have left a value.
        registry.set_swap_service(None, None).await.unwrap();
        assert_eq!(registry.swap_service().await.unwrap(), None);

        registry
            .set_swap_service(Some("node123".to_string()), Some("host:1234".to_string()))
            .await
            .unwrap();
        assert_eq!(
            registry.swap_service().await.unwrap(),
            Some(("node123".to_string(), "host:1234".to_string()))
        );

        registry.set_swap_service(None, None).await.unwrap();
        assert_eq!(registry.swap_service().await.unwrap(), None);
    }

    #[tokio::test]
    async fn max_nodes_defaults_to_20_and_set_max_nodes_updates_it() {
        let Some(database_url) = test_database_url() else {
            eprintln!("skipping: EMBER_TEST_DATABASE_URL not set");
            return;
        };
        let registry = Registry::connect(&database_url).await.unwrap();
        registry.migrate().await.unwrap();

        let _ = registry.max_nodes().await.unwrap();

        registry.set_max_nodes(5).await.unwrap();
        assert_eq!(registry.max_nodes().await.unwrap(), 5);

        // Restore the documented default so other tests/manual runs against
        // this same database aren't left with a surprising value.
        registry.set_max_nodes(20).await.unwrap();
    }

    // No dedicated round-trip test for `count_nodes` itself: it's a single
    // `SELECT COUNT(*) FROM nodes` with no logic of its own, and every test
    // in this file shares one database with real parallelism - asserting
    // on the *aggregate* row count (unlike every other test here, which
    // only ever checks its own row by id) races every other concurrently
    // running test's inserts/deletes with no way to isolate from them
    // through the public `Registry` API. Covered instead by manual
    // end-to-end verification of the max-nodes cap this backs
    // (`scheduler_service.rs`'s `provision_node`).
}
