// Plain-HTTP, cluster-internal, read-only endpoints for node pods' own
// plugins - no mTLS, unlike the public gRPC listener, since the data here
// (price pairs) is public anyway and the plugins have no ember client
// identity to present. Bound on its own port and exposed only through a
// ClusterIP Service (infra/k8s/ember/deployment.yaml), never the
// LoadBalancer.
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use domain::registry::{PricePair, Registry};

pub async fn serve(addr: String, registry: Registry) -> Result<(), Box<dyn std::error::Error>> {
    let app = Router::new()
        .route("/v1/price-pairs", get(price_pairs))
        .with_state(registry);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

/// Polled by every node's pricetiers-plugin (`pricetiers-ember-url`) - the
/// same shape as its own `pricetiers-pair` option, one entry per to_asset.
async fn price_pairs(State(registry): State<Registry>) -> Result<Json<Vec<PricePair>>, StatusCode> {
    registry.list_price_pairs().await.map(Json).map_err(|e| {
        tracing::warn!(error = %e, "listing price pairs");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}
