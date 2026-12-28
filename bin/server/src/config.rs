#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            other => Err(format!(
                "ENVIRONMENT must be \"development\" or \"production\", got {other:?}"
            )),
        }
    }
}

/// One entry of `SUPPORTED_ASSETS` — an asset `ListAssets` can offer, matching
/// whatever `cln-swap`'s own `PRICETIERS_PAIRS`/`ASSETCHAN_ASSETS` actually
/// quotes (see the infra repo's cln-swap manifest). `id` is the opaque
/// Liquid asset id `assetswap-plugin`/`pricetiers-plugin` already use as a
/// plain string — never interpreted here either, just carried through.
#[derive(Clone, Debug)]
pub struct SupportedAsset {
    pub id: String,
    pub symbol: String,
    pub name: String,
    /// Decimal places of one whole unit (Liquid asset precision): a balance
    /// of `n` base units is `n / 10^precision` of the asset. Optional 4th
    /// field of the entry, [`DEFAULT_ASSET_PRECISION`] when omitted.
    pub precision: u32,
}

/// Precision assumed when a `SUPPORTED_ASSETS` entry names none - 8, like
/// L-BTC itself and most issued Liquid assets (e.g. USDt).
pub const DEFAULT_ASSET_PRECISION: u32 = 8;

/// Liquid's own maximum asset precision.
const MAX_ASSET_PRECISION: u32 = 8;

/// elementsd JSON-RPC access to one wallet.
#[derive(Clone)]
pub struct ElementsRpcConfig {
    /// e.g. `http://elementsd.ember-nodes.svc.cluster.local:7041`
    pub url: String,
    pub user: String,
    pub password: String,
    pub wallet: String,
}

pub struct Config {
    pub environment: Environment,
    pub disable_mtls: bool,
    pub database_url: String,
    pub namespace: String,
    pub cln_image: String,
    pub bitcoind_secret_name: String,
    pub network: String,
    pub storage_size: String,
    pub storage_class: Option<String>,
    pub listen_addr: String,
    pub metrics_addr: String,
    /// Plain-HTTP, cluster-internal listener (`internal_http.rs`) - read-only
    /// data every node's plugins poll, currently just the price pairs.
    /// Never exposed through the public LoadBalancer.
    pub internal_addr: String,
    /// Plaintext, cluster-internal gRPC listener serving only
    /// `ember.explorer.v1.Explorer` (`explorer_service.rs`): public,
    /// read-only network data for public-facing services such as poker.
    /// Like `internal_addr`, exposed only through a ClusterIP Service and
    /// never the public LoadBalancer.
    pub internal_grpc_addr: String,
    /// Cluster-internal gRPC listener with mTLS (ember's CA), serving only
    /// `ember.wake.v1.Wake` (`wake_service.rs`) to the swap node. Exposed
    /// only through the ClusterIP Service, reachable only from cln-swap
    /// (networkpolicy.yaml).
    pub internal_wake_addr: String,
    /// The swap-service node's cln-grpc address (host:port), where the
    /// explorer reads gossip and swap records from. `None` (unset) turns
    /// the explorer's network calls off.
    pub swap_node_grpc_addr: Option<String>,
    /// How node pods reach `internal_addr`, templated into each node's
    /// `PRICETIERS_EMBER_URL` (`manifests.rs`).
    pub internal_url: String,
    /// Assets `ListAssets` offers — empty (the default) until
    /// `SUPPORTED_ASSETS` is actually set to something.
    pub supported_assets: Vec<SupportedAsset>,
    /// elementsd wallet the testnet faucet pays issued assets from
    /// (`FAUCET_ELEMENTS_*`); `None` = issued-asset faucets can't pay out.
    pub faucet_elements: Option<ElementsRpcConfig>,
    /// liquidtestnet.com's faucet API the L-BTC faucet asks
    /// (`LBTC_FAUCET_URL`).
    pub lbtc_faucet_url: String,
    /// Hostnames the public listener's own TLS certificate covers (see
    /// `main.rs`'s `ServerTlsConfig`) — whatever DNS name mobile clients
    /// and `ember-client` actually dial.
    pub listener_sans: Vec<String>,
    /// How often the idle reaper (`idle_reaper.rs`) checks for nodes past
    /// the idle timeout. The timeout itself is a live DB setting
    /// (`Registry::idle_timeout`, controlled by `ember-cli
    /// set-idle-timeout`), not a `Config` value — this is only the tick
    /// interval.
    pub idle_reap_interval: std::time::Duration,
    /// How long `node_proxy`'s wake path waits for a scaled-down node's
    /// pod to become ready again before failing the triggering call.
    pub node_wake_timeout: std::time::Duration,
    /// Times of day (UTC) when stopped nodes are started to catch up with
    /// the chain (`node_sync.rs`).
    pub sync_times: Vec<time::Time>,
    /// The same, for nodes not used for `sync_inactive_after`.
    pub sync_inactive_times: Vec<time::Time>,
    pub sync_inactive_after: std::time::Duration,
    /// How many nodes are synced at once; when one is done the next takes
    /// its place. 0 turns scheduled syncs off.
    pub sync_batch_size: u32,
}

impl Config {
    /// The `SUPPORTED_ASSETS` ids that are issued Liquid assets (64 hex
    /// chars), not a native coin like "lbtc" - what each node's
    /// assetchan.py is turned on for, since it only takes issued asset ids.
    pub fn issued_asset_ids(&self) -> Vec<String> {
        self.supported_assets
            .iter()
            .map(|a| a.id.clone())
            .filter(|id| id.len() == 64 && id.chars().all(|c| c.is_ascii_hexdigit()))
            .collect()
    }

    /// Every field comes from an env var - see `dev/README.md` / `dev/.env.example`
    /// for what each one means and its local-dev default. In prod they're set on the
    /// container directly (the infra repo's ember manifest); for local dev, `main.rs`
    /// loads `dev/.env` (gitignored, copied from `dev/.env.example`) before this runs.
    pub fn from_env() -> Result<Self, String> {
        let environment = Environment::parse(&required("ENVIRONMENT")?)?;
        let disable_mtls = env_bool("DISABLE_MTLS");
        validate_mtls(environment, disable_mtls)?;
        let namespace = or_default("K8S_NAMESPACE", "ember-nodes");

        Ok(Self {
            environment,
            disable_mtls,
            database_url: required("DATABASE_URL")?,
            internal_addr: or_default("INTERNAL_ADDR", "0.0.0.0:8080"),
            internal_grpc_addr: or_default("INTERNAL_GRPC_ADDR", "0.0.0.0:50052"),
            internal_wake_addr: or_default("INTERNAL_WAKE_ADDR", "0.0.0.0:50053"),
            swap_node_grpc_addr: std::env::var("SWAP_NODE_GRPC_ADDR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            internal_url: or_default(
                "INTERNAL_URL",
                &format!("http://ember-server-internal.{namespace}.svc.cluster.local:8080"),
            ),
            namespace,
            cln_image: or_default("CLN_IMAGE", "ember/cln:liquid-evm-swap-95cd625-76e2d7a"),
            bitcoind_secret_name: or_default("BITCOIND_SECRET_NAME", "bitcoind-credentials"),
            network: or_default("LIGHTNING_NETWORK", "liquid-regtest"),
            storage_size: or_default("NODE_STORAGE_SIZE", "1Gi"),
            storage_class: std::env::var("NODE_STORAGE_CLASS").ok(),
            listen_addr: or_default("LISTEN_ADDR", "0.0.0.0:50051"),
            metrics_addr: or_default("METRICS_ADDR", "0.0.0.0:9090"),
            listener_sans: or_default("LISTENER_SANS", "localhost")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            idle_reap_interval: duration_secs_env("IDLE_REAP_INTERVAL_SECS", 60)?,
            node_wake_timeout: duration_secs_env("NODE_WAKE_TIMEOUT_SECS", 30)?,
            sync_times: times_env("SYNC_TIMES_UTC", "00:00,12:00")?,
            sync_inactive_times: times_env("SYNC_INACTIVE_TIMES_UTC", "00:00")?,
            sync_inactive_after: duration_secs_env("SYNC_INACTIVE_AFTER_SECS", 14 * 24 * 3600)?,
            sync_batch_size: or_default("SYNC_BATCH_SIZE", "5")
                .parse()
                .map_err(|e| format!("SYNC_BATCH_SIZE must be a whole number: {e}"))?,
            supported_assets: parse_supported_assets(&or_default("SUPPORTED_ASSETS", ""))?,
            faucet_elements: faucet_elements_from_env(),
            lbtc_faucet_url: or_default("LBTC_FAUCET_URL", "https://liquidtestnet.com/api/faucet"),
        })
    }
}

/// The faucet wallet's elementsd RPC: FAUCET_ELEMENTS_RPCCONNECT/_RPCPORT/
/// _RPCUSER/_RPCPASSWORD (the same values every node's bitcoind-credentials
/// secret holds) plus FAUCET_ELEMENTS_WALLET, "faucet" by default. All four
/// connection values must be set, else there is no asset faucet.
fn faucet_elements_from_env() -> Option<ElementsRpcConfig> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    Some(ElementsRpcConfig {
        url: format!(
            "http://{}:{}",
            var("FAUCET_ELEMENTS_RPCCONNECT")?,
            var("FAUCET_ELEMENTS_RPCPORT")?
        ),
        user: var("FAUCET_ELEMENTS_RPCUSER")?,
        password: var("FAUCET_ELEMENTS_RPCPASSWORD")?,
        wallet: or_default("FAUCET_ELEMENTS_WALLET", "faucet"),
    })
}

fn required(key: &str) -> Result<String, String> {
    std::env::var(key).map_err(|_| format!("{key} must be set"))
}

fn or_default(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn duration_secs_env(key: &str, default_secs: u64) -> Result<std::time::Duration, String> {
    or_default(key, &default_secs.to_string())
        .parse::<u64>()
        .map(std::time::Duration::from_secs)
        .map_err(|e| format!("{key} must be an integer number of seconds: {e}"))
}

/// Comma-separated times of day, e.g. `00:00,12:00`.
fn times_env(key: &str, default: &str) -> Result<Vec<time::Time>, String> {
    parse_times(&or_default(key, default)).map_err(|e| format!("{key}: {e}"))
}

fn parse_times(raw: &str) -> Result<Vec<time::Time>, String> {
    raw.split(',')
        .map(str::trim)
        .map(|entry| {
            entry
                .split_once(':')
                .and_then(|(h, m)| time::Time::from_hms(h.parse().ok()?, m.parse().ok()?, 0).ok())
                .ok_or_else(|| format!("{entry:?} must be a time of day, HH:MM"))
        })
        .collect()
}

fn env_bool(key: &str) -> bool {
    matches!(std::env::var(key), Ok(v) if v == "true" || v == "1")
}

/// Parses `SUPPORTED_ASSETS`: comma-separated `id:symbol:name[:precision]`
/// entries, e.g. `lbtc:L-BTC:Liquid Bitcoin,usdt:L-USDt:Tether USD:8`.
/// `precision` defaults to [`DEFAULT_ASSET_PRECISION`]; a trailing field is
/// only taken as the precision when it's a number, so names may still
/// contain ':'. Empty input (the default) means no assets configured, not
/// an error.
fn parse_supported_assets(raw: &str) -> Result<Vec<SupportedAsset>, String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|entry| {
            let mut parts = entry.splitn(3, ':');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(id), Some(symbol), Some(rest)) if !id.is_empty() && !symbol.is_empty() => {
                    let (name, precision) = match rest.rsplit_once(':') {
                        Some((name, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                            let p: u32 = p.parse().map_err(|_| {
                                format!("SUPPORTED_ASSETS entry {entry:?}: bad precision {p:?}")
                            })?;
                            if p > MAX_ASSET_PRECISION {
                                return Err(format!(
                                    "SUPPORTED_ASSETS entry {entry:?}: precision {p} > {MAX_ASSET_PRECISION}"
                                ));
                            }
                            (name, p)
                        }
                        _ => (rest, DEFAULT_ASSET_PRECISION),
                    };
                    Ok(SupportedAsset {
                        id: id.to_string(),
                        symbol: symbol.to_string(),
                        name: name.to_string(),
                        precision,
                    })
                }
                _ => Err(format!(
                    "SUPPORTED_ASSETS entry {entry:?} must be \"id:symbol:name[:precision]\""
                )),
            }
        })
        .collect()
}

/// mTLS between ember-server and node pods is the only thing standing between a
/// caller's RPC and another user's CLN node (see README's note on cln-grpc trusting
/// any cert that chains to ember's CA) - disabling it must never be possible in
/// production, even if someone sets `DISABLE_MTLS` on the container by mistake.
fn validate_mtls(environment: Environment, disable_mtls: bool) -> Result<(), String> {
    if disable_mtls && environment == Environment::Production {
        return Err("DISABLE_MTLS cannot be set when ENVIRONMENT=production".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_times_reads_a_list_and_rejects_nonsense() {
        let hm = |h, m| time::Time::from_hms(h, m, 0).unwrap();
        assert_eq!(parse_times("00:00, 12:30").unwrap(), [hm(0, 0), hm(12, 30)]);
        for bad in ["", "12", "24:00", "12:60", "00:00,"] {
            assert!(parse_times(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn disable_mtls_allowed_in_development() {
        assert!(validate_mtls(Environment::Development, true).is_ok());
    }

    #[test]
    fn disable_mtls_rejected_in_production() {
        assert!(validate_mtls(Environment::Production, true).is_err());
    }

    #[test]
    fn mtls_enabled_allowed_in_either_environment() {
        assert!(validate_mtls(Environment::Development, false).is_ok());
        assert!(validate_mtls(Environment::Production, false).is_ok());
    }

    #[test]
    fn duration_secs_env_falls_back_to_default_when_unset() {
        let key = "EMBER_TEST_DURATION_SECS_ENV_UNSET";
        std::env::remove_var(key);
        assert_eq!(
            duration_secs_env(key, 42).unwrap(),
            std::time::Duration::from_secs(42)
        );
    }

    #[test]
    fn duration_secs_env_rejects_non_integer_values() {
        let key = "EMBER_TEST_DURATION_SECS_ENV_INVALID";
        std::env::set_var(key, "not-a-number");
        let err = duration_secs_env(key, 42).unwrap_err();
        assert!(err.contains(key));
        std::env::remove_var(key);
    }

    #[test]
    fn parse_supported_assets_empty_string_is_no_assets() {
        assert!(parse_supported_assets("").unwrap().is_empty());
    }

    #[test]
    fn parse_supported_assets_parses_multiple_entries() {
        let assets =
            parse_supported_assets("lbtc:L-BTC:Liquid Bitcoin,usdt:L-USDt:Tether USD").unwrap();
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].id, "lbtc");
        assert_eq!(assets[0].symbol, "L-BTC");
        assert_eq!(assets[0].name, "Liquid Bitcoin");
        assert_eq!(assets[1].id, "usdt");
        assert_eq!(assets[0].precision, DEFAULT_ASSET_PRECISION);
    }

    #[test]
    fn parse_supported_assets_reads_optional_precision() {
        let assets = parse_supported_assets(
            "usdt:L-USDt:Tether USD:8,pts:PTS:Points: v2:0,x:X:Name: with colon",
        )
        .unwrap();
        assert_eq!(
            (assets[0].name.as_str(), assets[0].precision),
            ("Tether USD", 8)
        );
        assert_eq!(
            (assets[1].name.as_str(), assets[1].precision),
            ("Points: v2", 0)
        );
        assert_eq!(
            (assets[2].name.as_str(), assets[2].precision),
            ("Name: with colon", DEFAULT_ASSET_PRECISION)
        );
        assert!(parse_supported_assets("usdt:L-USDt:Tether USD:9").is_err());
    }

    #[test]
    fn parse_supported_assets_rejects_malformed_entry() {
        assert!(parse_supported_assets("lbtc:L-BTC:Liquid Bitcoin,justanid").is_err());
    }
}
