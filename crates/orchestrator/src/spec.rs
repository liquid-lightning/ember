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
}
