mod assets_service;
mod auth;
mod channel_cache;
mod config;
mod idle_reaper;
mod internal_http;
mod node_proxy;
mod node_resolver;
mod scheduler_service;

use std::sync::Arc;

use channel_cache::ChannelCache;
use domain::registry::Registry;
use metrics_exporter_prometheus::PrometheusBuilder;
use node_resolver::NodeResolver;
use proto::cln::node_server::NodeServer;
use proto::ember::assets::v1::assets_server::AssetsServer;
use proto::ember::scheduler::v1::scheduler_server::SchedulerServer;
use scheduler::NodeScheduler;
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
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

    let channels = Arc::new(if config.disable_mtls {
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
    });

    let k8s_client = kube::Client::try_default().await?;
    let k8s = NodeScheduler::new(k8s_client);

    // Every caller — mobile clients and `ember-client`'s own baked-in
    // pre-auth "app" identity alike — must present a cert chaining to this
    // same CA before a request reaches any handler. `auth::device_node_id`
    // then reads *which* identity that cert carries; `Register`/`Recover`
    // don't need to (any cert valid enough to open the connection is
    // enough for those, per `domain::ca::CertificateAuthority::issue_app_cert`'s
    // docs).
    let listener_cert = ca.issue_listener_cert(config.listener_sans.clone())?;
    let tls = ServerTlsConfig::new()
        .identity(Identity::from_pem(
            listener_cert.cert_pem,
            listener_cert.key_pem,
        ))
        .client_ca_root(Certificate::from_pem(ca.ca_cert_pem()))
        .client_auth_optional(false);

    let resolver = NodeResolver::new(
        registry.clone(),
        channels.clone(),
        k8s.clone(),
        config.node_wake_timeout,
    );
    let node_proxy = node_proxy::NodeProxy::new(resolver.clone());
    let assets_service =
        assets_service::AssetsService::new(resolver, config.clone(), registry.clone());

    let internal_addr = config.internal_addr.clone();
    let internal_registry = registry.clone();
    tokio::spawn(async move {
        if let Err(e) = internal_http::serve(internal_addr, internal_registry).await {
            tracing::error!(error = %e, "internal HTTP listener stopped");
        }
    });

    tokio::spawn(idle_reaper::run(
        registry.clone(),
        k8s.clone(),
        channels.clone(),
        config.clone(),
    ));

    let scheduler_service =
        scheduler_service::SchedulerService::new(registry, ca, k8s, channels, config.clone());

    tracing::info!(
        addr = %config.listen_addr,
        metrics_addr = %config.metrics_addr,
        internal_addr = %config.internal_addr,
        environment = ?config.environment,
        "ember-server starting"
    );

    Server::builder()
        .tls_config(tls)?
        .layer(TraceLayer::new_for_grpc().on_request(record_request))
        .add_service(NodeServer::new(node_proxy))
        .add_service(SchedulerServer::new(scheduler_service))
        .add_service(AssetsServer::new(assets_service))
        .serve(addr)
        .await?;

    Ok(())
}
