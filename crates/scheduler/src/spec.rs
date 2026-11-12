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
}
