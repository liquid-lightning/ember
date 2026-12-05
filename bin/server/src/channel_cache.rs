use std::collections::HashMap;
use std::sync::RwLock;

use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};
use tonic::Status;

struct MtlsCreds {
    identity: Identity,
    ca_cert: Certificate,
}

/// Caches one `Channel` per node's grpc address so proxy calls don't reconnect
/// every time. `ember-server` presents a single shared client identity to every
/// node (see `domain::ca::CertificateAuthority::issue_client_cert`); each node's
/// own server cert (issued with the right SAN in `domain::ca::issue_server_cert`)
/// is what's actually checked against `ca_cert` here.
///
/// `tls` is `None` only when `Config::disable_mtls` is set, which `Config::from_env`
/// refuses outside `ENVIRONMENT=development` - see `config.rs`.
pub struct ChannelCache {
    tls: Option<MtlsCreds>,
    channels: RwLock<HashMap<String, Channel>>,
}

impl ChannelCache {
    pub fn mtls(client_cert_pem: String, client_key_pem: String, ca_cert_pem: String) -> Self {
        Self {
            tls: Some(MtlsCreds {
                identity: Identity::from_pem(client_cert_pem, client_key_pem),
                ca_cert: Certificate::from_pem(ca_cert_pem),
            }),
            channels: RwLock::new(HashMap::new()),
        }
    }

    pub fn insecure() -> Self {
        Self {
            tls: None,
            channels: RwLock::new(HashMap::new()),
        }
    }

    pub async fn get_or_connect(&self, grpc_addr: &str) -> Result<Channel, Status> {
        if let Some(channel) = self.cached(grpc_addr) {
            return Ok(channel);
        }

        let scheme = if self.tls.is_some() { "https" } else { "http" };
        let mut endpoint = Channel::from_shared(format!("{scheme}://{grpc_addr}"))
            .map_err(|e| Status::internal(format!("invalid node address {grpc_addr}: {e}")))?;

        if let Some(creds) = &self.tls {
            let tls = ClientTlsConfig::new()
                .ca_certificate(creds.ca_cert.clone())
                .identity(creds.identity.clone());
            endpoint = endpoint
                .tls_config(tls)
                .map_err(|e| Status::internal(e.to_string()))?;
        }

        let channel = endpoint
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

    /// Drops any cached connection to `grpc_addr`. The Service DNS name
    /// never changes across a scale 0->1 cycle, but the pod behind it does
    /// — evicting guarantees the next `get_or_connect` dials fresh rather
    /// than depending on tonic's own reconnect timing for a user-facing
    /// wait (see `node_proxy::NodeProxy::wake`). Also drops the connection
    /// to the node's AssetSwap service (`scheduler::assetswap_addr`).
    pub fn evict(&self, grpc_addr: &str) {
        let mut channels = self.channels.write().unwrap();
        channels.remove(grpc_addr);
        channels.remove(&scheduler::assetswap_addr(grpc_addr));
    }
}
