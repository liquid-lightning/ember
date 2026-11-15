use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ca::{CertError, CertificateAuthority};

const CREATE_TABLE_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS nodes (
    id uuid PRIMARY KEY,
    user_id text NOT NULL,
    namespace text NOT NULL,
    phase text NOT NULL,
    grpc_addr text NOT NULL,
    cert_secret_ref text NOT NULL,
    auth_pubkey bytea,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
)
"#;

/// Additive, so it's safe to run against a `nodes` table created before
/// `auth_pubkey` existed — `CREATE TABLE IF NOT EXISTS` above wouldn't pick
/// up a column added to the definition after the table already exists.
const ADD_AUTH_PUBKEY_COLUMN_SQL: &str =
    "ALTER TABLE nodes ADD COLUMN IF NOT EXISTS auth_pubkey bytea";

/// `node_id` is this registration's recovery identity (see `domain::auth`):
/// one node per key by construction (a fresh key is minted per
/// registration), so a plain unique index is enough to look a node up by
/// it on `Recover`, with no risk of two live rows colliding.
const CREATE_AUTH_PUBKEY_INDEX_SQL: &str = r#"
CREATE UNIQUE INDEX IF NOT EXISTS nodes_auth_pubkey_idx ON nodes (auth_pubkey)
    WHERE auth_pubkey IS NOT NULL
"#;

/// A single-row table: `id` defaults to (and is constrained to) `true`,
/// so at most one CA can ever be stored. This is ember's own long-lived
/// signing identity, not a node record, but it rides on the same pool
/// since there's nothing else for it to share storage with yet.
const CREATE_CA_TABLE_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ca (
    id boolean PRIMARY KEY DEFAULT true,
    ca_cert_pem text NOT NULL,
    ca_key_pem text NOT NULL,
    CONSTRAINT ca_singleton CHECK (id)
)
"#;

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

    /// Creates the `nodes` table if it doesn't already exist. There's
    /// exactly one table with no foreign keys, so a hand-rolled
    /// `CREATE TABLE IF NOT EXISTS` is enough — no migration framework.
    /// `CREATE TABLE IF NOT EXISTS` isn't safe against two callers
    /// racing each other (the Postgres catalog insert it does under
    /// the hood can still collide), which matters here since multiple
    /// `ember-server` replicas may call this concurrently on boot. An
    /// advisory lock serializes it.
    pub async fn migrate(&self) -> Result<(), sqlx::Error> {
        const MIGRATION_LOCK_KEY: i64 = 0x656d6265725f6462; // "ember_db" in hex, arbitrary but fixed

        let mut conn = self.pool.acquire().await?;
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(MIGRATION_LOCK_KEY)
            .execute(&mut *conn)
            .await?;

        let result = async {
            sqlx::query(CREATE_TABLE_SQL).execute(&mut *conn).await?;
            sqlx::query(ADD_AUTH_PUBKEY_COLUMN_SQL)
                .execute(&mut *conn)
                .await?;
            sqlx::query(CREATE_AUTH_PUBKEY_INDEX_SQL)
                .execute(&mut *conn)
                .await?;
            sqlx::query(CREATE_CA_TABLE_SQL).execute(&mut *conn).await?;
            Ok(())
        }
        .await;

        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(MIGRATION_LOCK_KEY)
            .execute(&mut *conn)
            .await?;

        result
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
            INSERT INTO nodes (id, user_id, namespace, phase, grpc_addr, cert_secret_ref, auth_pubkey)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            RETURNING id, user_id, namespace, phase, grpc_addr, cert_secret_ref, auth_pubkey, created_at, updated_at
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
                grpc_addr: "cln-demo.ember-nodes.svc.cluster.local:9736",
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
}
