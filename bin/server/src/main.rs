mod auth;
mod channel_cache;
mod config;
mod node_proxy;
mod orchestrator_service;

use std::sync::Arc;

use channel_cache::ChannelCache;
use domain::registry::Registry;
use metrics_exporter_prometheus::PrometheusBuilder;
use orchestrator::NodeOrchestrator;
use proto::cln::node_server::NodeServer;
use proto::ember::orchestrator::v1::orchestrator_server::OrchestratorServer;
use tonic::transport::Server;
use tower_http::trace::TraceLayer;

use config::Config;

fn record_request<B>(request: &http::Request<B>, _span: &tracing::Span) {
    metrics::counter!("ember_grpc_requests_total", "path" => request.uri().path().to_string())
        .increment(1);
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Local-dev convenience: loads env vars from dev/.env if present (see
    // dev/README.md), a no-op everywhere else since that file is gitignored
    // and never shipped in the prod image.
    let _ = dotenvy::from_path("dev/.env");

    tracing_subscriber::fmt::init();

    let config = Arc::new(Config::from_env()?);
    let addr = config.listen_addr.parse()?;
    let metrics_addr: std::net::SocketAddr = config.metrics_addr.parse()?;

    PrometheusBuilder::new()
        .with_http_listener(metrics_addr)
        .install()?;

    let registry = Registry::connect(&config.database_url).await?;
    registry.migrate().await?;
    let ca = registry.load_or_create_ca().await?;

    let channels = if config.disable_mtls {
        tracing::warn!(
            "DISABLE_MTLS is set - connecting to node pods without mTLS (development only)"
        );
        ChannelCache::insecure()
    } else {
        let client_cert = ca.issue_client_cert()?;
        ChannelCache::mtls(
            client_cert.cert_pem,
            client_cert.key_pem,
            ca.ca_cert_pem().to_string(),
        )
    };

    let k8s_client = kube::Client::try_default().await?;
    let k8s = NodeOrchestrator::new(k8s_client);

    let node_proxy = node_proxy::NodeProxy::new(registry.clone(), channels);
    let orchestrator_service =
        orchestrator_service::OrchestratorService::new(registry, ca, k8s, config.clone());

    tracing::info!(
        addr = %config.listen_addr,
        metrics_addr = %config.metrics_addr,
        environment = ?config.environment,
        "ember-server starting"
    );

    Server::builder()
        .layer(TraceLayer::new_for_grpc().on_request(record_request))
        .add_service(NodeServer::new(node_proxy))
        .add_service(OrchestratorServer::new(orchestrator_service))
        .serve(addr)
        .await?;

    Ok(())
}
