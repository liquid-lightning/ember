pub struct Config {
    pub database_url: String,
    pub namespace: String,
    pub cln_image: String,
    pub bitcoind_secret_name: String,
    pub network: String,
    pub storage_size: String,
    pub storage_class: Option<String>,
    pub listen_addr: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            database_url: required("DATABASE_URL")?,
            namespace: or_default("K8S_NAMESPACE", "ember-nodes"),
            cln_image: or_default("CLN_IMAGE", "ember/cln:v26.06.10"),
            bitcoind_secret_name: or_default("BITCOIND_SECRET_NAME", "bitcoind-credentials"),
            network: or_default("LIGHTNING_NETWORK", "regtest"),
            storage_size: or_default("NODE_STORAGE_SIZE", "1Gi"),
            storage_class: std::env::var("NODE_STORAGE_CLASS").ok(),
            listen_addr: or_default("LISTEN_ADDR", "0.0.0.0:50051"),
        })
    }
}

fn required(key: &str) -> Result<String, String> {
    std::env::var(key).map_err(|_| format!("{key} must be set"))
}

fn or_default(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}
