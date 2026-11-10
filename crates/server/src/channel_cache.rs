use std::collections::HashMap;
use std::sync::RwLock;

use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};
use tonic::Status;

/// Caches one mTLS `Channel` per node's grpc address so proxy calls
/// don't reconnect every time. `ember-server` presents a single
/// shared client identity to every node (see
/// `domain::ca::CertificateAuthority::issue_client_cert`); each node's
/// own server cert (issued with the right SAN in
/// `domain::ca::issue_server_cert`) is what's actually checked against
/// `ca_cert` here.
pub struct ChannelCache {
    identity: Identity,
    ca_cert: Certificate,
    channels: RwLock<HashMap<String, Channel>>,
}

impl ChannelCache {
    pub fn new(client_cert_pem: String, client_key_pem: String, ca_cert_pem: String) -> Self {
        Self {
            identity: Identity::from_pem(client_cert_pem, client_key_pem),
            ca_cert: Certificate::from_pem(ca_cert_pem),
            channels: RwLock::new(HashMap::new()),
        }
    }

    pub async fn get_or_connect(&self, grpc_addr: &str) -> Result<Channel, Status> {
        if let Some(channel) = self.cached(grpc_addr) {
            return Ok(channel);
        }

        let tls = ClientTlsConfig::new()
            .ca_certificate(self.ca_cert.clone())
            .identity(self.identity.clone());

        let channel = Channel::from_shared(format!("https://{grpc_addr}"))
            .map_err(|e| Status::internal(format!("invalid node address {grpc_addr}: {e}")))?
            .tls_config(tls)
            .map_err(|e| Status::internal(e.to_string()))?
            .connect()
            .await
            .map_err(|e| Status::unavailable(format!("connecting to node: {e}")))?;

        self.channels
            .write()
            .unwrap()
            .insert(grpc_addr.to_string(), channel.clone());
        Ok(channel)
    }

    fn cached(&self, grpc_addr: &str) -> Option<Channel> {
        self.channels.read().unwrap().get(grpc_addr).cloned()
    }
}
