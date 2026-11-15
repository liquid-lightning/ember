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
}

impl Config {
    /// Every field comes from an env var - see `dev/README.md` / `dev/.env.example`
    /// for what each one means and its local-dev default. In prod they're set on the
    /// container directly (`infra/k8s/deployment.yaml`); for local dev, `main.rs`
    /// loads `dev/.env` (gitignored, copied from `dev/.env.example`) before this runs.
    pub fn from_env() -> Result<Self, String> {
        let environment = Environment::parse(&required("ENVIRONMENT")?)?;
        let disable_mtls = env_bool("DISABLE_MTLS");
        validate_mtls(environment, disable_mtls)?;

        Ok(Self {
            environment,
            disable_mtls,
            database_url: required("DATABASE_URL")?,
            namespace: or_default("K8S_NAMESPACE", "ember-nodes"),
            cln_image: or_default("CLN_IMAGE", "ember/cln:master-e3d2377"),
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
        })
    }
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

fn env_bool(key: &str) -> bool {
    matches!(std::env::var(key), Ok(v) if v == "true" || v == "1")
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
}
