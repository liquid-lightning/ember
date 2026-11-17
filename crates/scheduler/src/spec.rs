#[derive(Debug, Clone)]
pub struct CertBundle {
    pub ca_pem: Vec<u8>,
    pub ca_key_pem: Vec<u8>,
    pub server_pem: Vec<u8>,
    pub server_key_pem: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct NodeDeploymentSpec {
    pub node_id: String,
    pub namespace: String,
    pub image: String,
    pub network: String,
    pub storage_size: String,
    pub storage_class: Option<String>,
    pub bitcoind_secret_name: String,
    pub certs: CertBundle,
    /// CLN's `hsm_secret` file content (see `domain::mnemonic::hsm_secret_file`),
    /// seeded into the pod before `lightningd`'s first start so the
    /// node's wallet keys come from the registered/recovered mnemonic
    /// rather than a freshly auto-generated one.
    pub hsm_secret: Vec<u8>,
    /// The swap-service node's own node_id, templated into this node's
    /// `ASSETSWAP_PROVIDER` env var (`manifests.rs`) so its
    /// assetswap-plugin trusts it for cross-asset swaps. `None` when
    /// `Config::swap_service_node_id` isn't set — the plugin just doesn't
    /// load on this node at all (see `infra/images/cln/entrypoint.sh`).
    pub assetswap_provider: Option<String>,
    /// Issued Liquid asset ids this node's assetchan.py is turned on for
    /// (`ASSETCHAN_ASSETS`). Every node needs it, not just the swap
    /// provider: it's what creates an asset invoice (`assetchan-invoice`)
    /// and what lets a payer keep its route out of other assets' channels
    /// (`assetchan-listchannels`). Empty means assetchan.py isn't loaded.
    pub assetchan_assets: Vec<String>,
    /// Where this node's pricetiers-plugin polls price pairs from
    /// (`PRICETIERS_EMBER_URL`) - ember-server's internal HTTP endpoint.
    pub pricetiers_ember_url: Option<String>,
}
