mod auth;
mod channel_cache;
mod config;
mod node_proxy;
mod orchestrator_service;

use std::sync::Arc;

use channel_cache::ChannelCache;
use domain::registry::Registry;
use orchestrator::NodeOrchestrator;
use proto::cln::node_server::NodeServer;
use proto::ember::orchestrator::v1::orchestrator_server::OrchestratorServer;
use tonic::transport::Server;

use config::Config;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let config = Arc::new(Config::from_env()?);
    let addr = config.listen_addr.parse()?;

    let registry = Registry::connect(&config.database_url).await?;
    registry.migrate().await?;
    let ca = registry.load_or_create_ca().await?;

    let client_cert = ca.issue_client_cert()?;
    let channels = ChannelCache::new(
        client_cert.cert_pem,
        client_cert.key_pem,
        ca.ca_cert_pem().to_string(),
    );

    let k8s_client = kube::Client::try_default().await?;
    let k8s = NodeOrchestrator::new(k8s_client);

    let node_proxy = node_proxy::NodeProxy::new(registry.clone(), channels);
    let orchestrator_service =
        orchestrator_service::OrchestratorService::new(registry, ca, k8s, config.clone());

    tracing::info!(addr = %config.listen_addr, "ember-server starting");

    Server::builder()
        .add_service(NodeServer::new(node_proxy))
        .add_service(OrchestratorServer::new(orchestrator_service))
        .serve(addr)
        .await?;

    Ok(())
}
