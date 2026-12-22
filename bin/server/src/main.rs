mod assets_service;
mod auth;
mod channel_cache;
mod config;
mod explorer_service;
mod faucet;
mod idle_reaper;
mod internal_http;
mod node_proxy;
mod node_resolver;
mod node_sync;
mod scheduler_service;
mod swap_link;
mod wake_service;

use std::sync::Arc;

use channel_cache::ChannelCache;
use domain::registry::Registry;
use metrics_exporter_prometheus::PrometheusBuilder;
use node_resolver::NodeResolver;
use proto::cln::node_server::NodeServer;
use proto::ember::assets::v1::assets_server::AssetsServer;
use proto::ember::explorer::v1::explorer_server::ExplorerServer;
use proto::ember::scheduler::v1::scheduler_server::SchedulerServer;
use proto::ember::wake::v1::wake_server::WakeServer;
use scheduler::NodeScheduler;
use std::time::Duration;

use tonic::transport::server::{TcpConnectInfo, TlsConnectInfo};
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tower_http::trace::TraceLayer;

use config::Config;

// Per-request logging. Every gRPC call gets an INFO span carrying the
// method, the caller's address and its certificate identity (node id for
// device certs), so every line logged while handling it - including the
// node lifecycle events below - is attributable to a request. Each call
// logs "request" on arrival and "ok"/"failed" when it completes.
fn request_span<B>(request: &http::Request<B>) -> tracing::Span {
    let conn = request.extensions().get::<TlsConnectInfo<TcpConnectInfo>>();
    // The internal listener is plaintext: its connections carry a bare
    // TcpConnectInfo instead.
    let peer = conn
        .and_then(|c| c.get_ref().remote_addr())
        .or_else(|| {
            request
                .extensions()
                .get::<TcpConnectInfo>()
                .and_then(|c| c.remote_addr())
        })
        .map(|a| a.to_string())
        .unwrap_or_else(|| "-".to_string());
    let caller = conn
        .and_then(|c| c.peer_certs())
        .and_then(|certs| certs.first().map(|leaf| auth::describe_caller(leaf)))
        .unwrap_or_else(|| "-".to_string());
    tracing::info_span!("grpc", method = %request.uri().path(), %peer, %caller)
}

fn record_request<B>(request: &http::Request<B>, _span: &tracing::Span) {
    metrics::counter!("ember_grpc_requests_total", "path" => request.uri().path().to_string())
        .increment(1);
    tracing::info!("request");
}

fn log_status(status: &tonic::Status, elapsed: Duration) {
    let latency_ms = elapsed.as_millis() as u64;
    if status.code() == tonic::Code::Ok {
        tracing::info!(latency_ms, "ok");
    } else {
        tracing::warn!(
            code = ?status.code(),
            message = %status.message(),
            latency_ms,
            "failed"
        );
    }
}

// A handler's error comes back trailers-only (grpc-status in the response
// headers), so it's logged here; a successful response carries its status
// in the trailers instead, logged by `log_eos` once the body ends.
fn log_response<B>(response: &http::Response<B>, latency: Duration, _span: &tracing::Span) {
    if let Some(status) = tonic::Status::from_header_map(response.headers()) {
        log_status(&status, latency);
    }
}

fn log_eos(trailers: Option<&http::HeaderMap>, stream_duration: Duration, _span: &tracing::Span) {
    match trailers.and_then(tonic::Status::from_header_map) {
        Some(status) => log_status(&status, stream_duration),
        None => tracing::info!("finished without grpc-status"),
    }
}

// Startup snapshot of what ListAssets will offer: each SUPPORTED_ASSETS
// entry with its reference price pair, picked the same way assets_service.rs
// does (to_asset == asset id, paid in L-BTC when there's such a pair). Prices are a live DB setting (`ember-cli
// set-price-pair`), so this is only what they were at boot.
async fn log_supported_assets(config: &Config, registry: &Registry) {
    let pairs = match registry.list_price_pairs().await {
        Ok(pairs) => pairs,
        Err(e) => {
            tracing::warn!(error = %e, "listing price pairs for startup log");
            Vec::new()
        }
    };
    if config.supported_assets.is_empty() {
        tracing::warn!("no supported assets (SUPPORTED_ASSETS is empty)");
    }
    for asset in &config.supported_assets {
        match pairs
            .iter()
            .filter(|p| p.to_asset == asset.id)
            .min_by_key(|p| p.from_asset != "lbtc")
        {
            Some(p) => tracing::info!(
                symbol = %asset.symbol,
                name = %asset.name,
                id = %asset.id,
                precision = asset.precision,
                from_asset = %p.from_asset,
                rate_ppm = p.rate_ppm,
                fee_base_msat = p.fee_base_msat,
                "supported asset"
            ),
            None => tracing::warn!(
                symbol = %asset.symbol,
                name = %asset.name,
                id = %asset.id,
                precision = asset.precision,
                "supported asset has no price pair (ember-cli set-price-pair)"
            ),
        }
    }
    // Either side of a pair may be an issued asset (a reverse pair buys
    // L-BTC with one). L-BTC is always quotable, listed there or not.
    for p in &pairs {
        let unsupported = [&p.from_asset, &p.to_asset]
            .into_iter()
            .any(|id| id != "lbtc" && !config.supported_assets.iter().any(|a| &a.id == id));
        if unsupported {
            tracing::warn!(
                to_asset = %p.to_asset,
                from_asset = %p.from_asset,
                rate_ppm = p.rate_ppm,
                "price pair for an asset not in SUPPORTED_ASSETS"
            );
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Local-dev convenience: loads env vars from dev/.env if present (see
    // dev/README.md), a no-op everywhere else since that file is gitignored
    // and never shipped in the prod image.
    let _ = dotenvy::from_path("dev/.env");

    // Plain text when not on a terminal (kubectl logs), so lines aren't
    // littered with ANSI colour codes. Level via RUST_LOG (default info).
    tracing_subscriber::fmt()
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let config = Arc::new(Config::from_env()?);
    let addr = config.listen_addr.parse()?;
    let metrics_addr: std::net::SocketAddr = config.metrics_addr.parse()?;

    PrometheusBuilder::new()
        .with_http_listener(metrics_addr)
        .install()?;

    let registry = Registry::connect(&config.database_url).await?;
    registry.migrate().await?;
    log_supported_assets(&config, &registry).await;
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
    let wake = wake_service::WakeService::new(registry.clone(), resolver.clone(), channels.clone());
    let node_proxy = node_proxy::NodeProxy::new(resolver.clone());
    let node_sync = node_sync::NodeSync {
        registry: registry.clone(),
        channels: channels.clone(),
        resolver: resolver.clone(),
    };
    let assets_service =
        assets_service::AssetsService::new(resolver, config.clone(), registry.clone());

    let internal_addr = config.internal_addr.clone();
    let internal_registry = registry.clone();
    tokio::spawn(async move {
        if let Err(e) = internal_http::serve(internal_addr, internal_registry).await {
            tracing::error!(error = %e, "internal HTTP listener stopped");
        }
    });

    // Public, read-only network data for public-facing services (poker):
    // plaintext and cluster-internal like the HTTP listener above - see
    // explorer_service.rs for why it needs no caller identity.
    if config.swap_node_grpc_addr.is_none() {
        tracing::warn!("SWAP_NODE_GRPC_ADDR is not set - the explorer can't reach the swap node");
    }
    let explorer = explorer_service::ExplorerService::new(
        explorer_service::ClnSwapNode::new(channels.clone(), config.swap_node_grpc_addr.clone()),
        registry.clone(),
        config.supported_assets.clone(),
    );
    let internal_grpc_addr: std::net::SocketAddr = config.internal_grpc_addr.parse()?;
    tokio::spawn(async move {
        let result = Server::builder()
            .layer(
                TraceLayer::new_for_grpc()
                    .make_span_with(request_span)
                    .on_request(record_request)
                    .on_response(log_response)
                    .on_eos(log_eos)
                    .on_failure(()),
            )
            .add_service(ExplorerServer::new(explorer))
            .serve(internal_grpc_addr)
            .await;
        if let Err(e) = result {
            tracing::error!(error = %e, "internal gRPC listener stopped");
        }
    });

    // Wake, for the swap node only: mTLS against ember's CA like the public
    // listener, and the service itself accepts one client CN
    // (wake_service.rs). Cluster-internal: its Service is ClusterIP.
    let internal_wake_addr: std::net::SocketAddr = config.internal_wake_addr.parse()?;
    // Its own server cert: the swap node dials the internal Service's DNS
    // name, which LISTENER_SANS (the public listener's) doesn't cover.
    let wake_cert = ca.issue_listener_cert(vec![
        "ember-server-internal".to_string(),
        format!(
            "ember-server-internal.{}.svc.cluster.local",
            config.namespace
        ),
        "localhost".to_string(),
    ])?;
    let wake_tls = ServerTlsConfig::new()
        .identity(Identity::from_pem(wake_cert.cert_pem, wake_cert.key_pem))
        .client_ca_root(Certificate::from_pem(ca.ca_cert_pem()))
        .client_auth_optional(false);
    tokio::spawn(async move {
        let server = match Server::builder().tls_config(wake_tls) {
            Ok(server) => server,
            Err(e) => {
                tracing::error!(error = %e, "internal Wake listener: bad TLS config");
                return;
            }
        };
        let result = server
            .layer(
                TraceLayer::new_for_grpc()
                    .make_span_with(request_span)
                    .on_request(record_request)
                    .on_response(log_response)
                    .on_eos(log_eos)
                    .on_failure(()),
            )
            .add_service(WakeServer::new(wake))
            .serve(internal_wake_addr)
            .await;
        if let Err(e) = result {
            tracing::error!(error = %e, "internal Wake listener stopped");
        }
    });

    tokio::spawn(idle_reaper::run(
        registry.clone(),
        k8s.clone(),
        channels.clone(),
        config.clone(),
    ));
    tokio::spawn(node_sync.run(config.clone()));

    let scheduler_service =
        scheduler_service::SchedulerService::new(registry, ca, k8s, channels, config.clone());

    tracing::info!(
        addr = %config.listen_addr,
        metrics_addr = %config.metrics_addr,
        internal_addr = %config.internal_addr,
        internal_grpc_addr = %config.internal_grpc_addr,
        internal_wake_addr = %config.internal_wake_addr,
        environment = ?config.environment,
        "ember-server starting"
    );

    Server::builder()
        .tls_config(tls)?
        .layer(
            TraceLayer::new_for_grpc()
                .make_span_with(request_span)
                .on_request(record_request)
                .on_response(log_response)
                .on_eos(log_eos)
                // Failures are already logged by log_response/log_eos.
                .on_failure(()),
        )
        .add_service(NodeServer::new(node_proxy))
        .add_service(SchedulerServer::new(scheduler_service))
        .add_service(AssetsServer::new(assets_service))
        .serve(addr)
        .await?;

    Ok(())
}
