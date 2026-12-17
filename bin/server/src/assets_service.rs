// ember's own client-facing contract for cross-asset payments
// (proto/ember/assets.proto) - NOT a mirror of CLN's own RPCs, unlike
// node_proxy.rs. AssetInvoice/QuoteAssetInvoice/PayAssetInvoice proxy to
// the caller's own node's cln.assetswap.v1.AssetSwap service (served by
// assetswap-plugin itself, from liquid-lightning/cln-plugins, on
// scheduler::ASSETSWAP_GRPC_PORT), reusing the same NodeResolver
// node_proxy.rs does. ListAssets is pure server-side config, no per-node call at all.
use std::sync::Arc;

use base64::Engine as _;
use proto::cln::assetswap::v1::asset_swap_client::AssetSwapClient;
use proto::ember::assets::v1::assets_server::Assets;
use proto::ember::assets::v1::{
    Asset, AssetBalance, AssetInvoiceRequest, AssetInvoiceResponse, AssetPrice, AssetQuoteTier,
    AssetTxAmount, AssetTxOutput, AssetUtxo, AssetWalletTx, ClaimFaucetRequest,
    ClaimFaucetResponse, GetAssetBalancesRequest, GetAssetBalancesResponse, GetFaucetRequest,
    GetFaucetResponse, GetSwapServiceRequest, GetSwapServiceResponse, ListAssetTransactionsRequest,
    ListAssetTransactionsResponse, ListAssetUtxosRequest, ListAssetUtxosResponse,
    ListAssetsRequest, ListAssetsResponse, NewAssetAddressRequest, NewAssetAddressResponse,
    OpenAssetChannelRequest, OpenAssetChannelResponse, PayAssetInvoiceRequest,
    PayAssetInvoiceResponse, QuoteAssetInvoiceRequest, QuoteAssetInvoiceResponse, SendAssetRequest,
    SendAssetResponse,
};
use serde::Deserialize;
use tonic::transport::Channel;
use tonic::{Code, Request, Response, Status};

use crate::config::Config;
use crate::node_resolver::NodeResolver;
use domain::registry::{FaucetAsset, FaucetReservation, NodeRecord, Registry};
use proto::cln::node_client::NodeClient;

use crate::faucet;

/// An asset's reference price pair: the one that buys `asset_id`, paid in
/// L-BTC when there's such a pair, else whichever pair buys it first.
/// Shared with `explorer_service.rs`, so both APIs quote the same price.
pub(crate) fn reference_pair<'a>(
    pairs: &'a [domain::registry::PricePair],
    asset_id: &str,
) -> Option<&'a domain::registry::PricePair> {
    pairs
        .iter()
        .filter(|p| p.to_asset == asset_id)
        .min_by_key(|p| p.from_asset != "lbtc")
}

pub struct AssetsService {
    resolver: NodeResolver,
    config: Arc<Config>,
    registry: Registry,
}

impl AssetsService {
    pub fn new(resolver: NodeResolver, config: Arc<Config>, registry: Registry) -> Self {
        Self {
            resolver,
            config,
            registry,
        }
    }

    async fn client_for<T>(
        &self,
        request: &Request<T>,
    ) -> Result<AssetSwapClient<Channel>, Status> {
        let (node, _) = self.resolver.resolve(request).await?;
        Ok(AssetSwapClient::new(
            self.resolver.assetswap_channel(&node).await?,
        ))
    }

    /// Whether the faucet cooldown skips this node: listed in
    /// `faucet_exempt_nodes` by its ember id or by its public key (what
    /// the app shows as Node ID - fetched only when the list isn't empty).
    async fn faucet_exempt(&self, record: &NodeRecord, channel: &Channel) -> Result<bool, Status> {
        let exempt = self.registry.list_faucet_exempt().await.map_err(db_err)?;
        if exempt.is_empty() {
            return Ok(false);
        }
        if exempt
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&record.id.to_string()))
        {
            return Ok(true);
        }
        let info = NodeClient::new(channel.clone())
            .getinfo(proto::cln::GetinfoRequest {})
            .await?
            .into_inner();
        let pubkey = hex::encode(info.id);
        Ok(exempt.iter().any(|n| n.eq_ignore_ascii_case(&pubkey)))
    }

    /// The faucet's payout for `asset`, in msat.
    fn faucet_amount_msat(faucet: &FaucetAsset) -> u64 {
        if faucet.asset == "lbtc" {
            faucet::LBTC_FAUCET_AMOUNT_SAT * 1000
        } else {
            (faucet.amount_base_units as u64).saturating_mul(1000)
        }
    }
}

fn db_err(e: sqlx::Error) -> Status {
    tracing::error!(error = %e, "faucet database call");
    Status::internal("faucet database call failed")
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// assetswap-plugin's own `assetinvoice` RPC wrapper format
/// (cln-plugins' `swap-plugin/src/assetinvoice.rs`'s `AssetInvoiceWrapper`,
/// base64 URL_SAFE_NO_PAD-encoded JSON) - decoded here purely so
/// `AssetInvoiceResponse` can carry `bolt11`/`payment_hash` for display,
/// since the underlying plugin RPC only returns the wrapped string itself.
#[derive(Deserialize)]
struct AssetInvoiceWrapper {
    bolt11: String,
    payment_hash: String,
}

fn decode_wrapper_for_display(wrapped: &str) -> (String, String) {
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(wrapped)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<AssetInvoiceWrapper>(&bytes).ok());
    match decoded {
        Some(w) => (w.bolt11, w.payment_hash),
        // Best-effort: a malformed wrapper still gets returned to the
        // caller as-is (the per-node RPC already succeeded), just without
        // the convenience fields - the caller has `wrapped` either way.
        None => (String::new(), String::new()),
    }
}

#[tonic::async_trait]
impl Assets for AssetsService {
    async fn list_assets(
        &self,
        _request: Request<ListAssetsRequest>,
    ) -> Result<Response<ListAssetsResponse>, Status> {
        let pairs = self.registry.list_price_pairs().await.map_err(|e| {
            tracing::error!(error = %e, "listing price pairs");
            Status::internal("listing price pairs failed")
        })?;
        let assets = self
            .config
            .supported_assets
            .iter()
            .map(|a| Asset {
                id: a.id.clone(),
                symbol: a.symbol.clone(),
                name: a.name.clone(),
                precision: Some(a.precision),
                // The asset's reference price: in L-BTC when there's such a
                // pair, else whichever pair buys it first.
                price: reference_pair(&pairs, &a.id).map(|p| AssetPrice {
                    from_asset: p.from_asset.clone(),
                    rate_ppm: p.rate_ppm as u64,
                    fee_base_msat: p.fee_base_msat as u64,
                }),
            })
            .collect();
        Ok(Response::new(ListAssetsResponse { assets }))
    }

    async fn asset_invoice(
        &self,
        request: Request<AssetInvoiceRequest>,
    ) -> Result<Response<AssetInvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let req = request.into_inner();
        let result = client
            .asset_invoice(proto::cln::assetswap::v1::AssetInvoiceRequest {
                amount_msat: req.amount_msat,
                label: req.label,
                description: req.description,
                asset: req.asset,
            })
            .await?
            .into_inner();
        let (bolt11, payment_hash) = decode_wrapper_for_display(&result.wrapped);
        Ok(Response::new(AssetInvoiceResponse {
            wrapped: result.wrapped,
            bolt11,
            payment_hash,
        }))
    }

    async fn quote_asset_invoice(
        &self,
        request: Request<QuoteAssetInvoiceRequest>,
    ) -> Result<Response<QuoteAssetInvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let req = request.into_inner();
        let result = client
            .quote_asset_invoice(proto::cln::assetswap::v1::QuoteAssetInvoiceRequest {
                wrapped: req.wrapped,
                from_asset: req.from_asset,
            })
            .await?
            .into_inner();
        Ok(Response::new(QuoteAssetInvoiceResponse {
            from_asset: result.from_asset,
            rate_ppm: result.rate_ppm,
            fee_base_msat: result.fee_base_msat,
            tiers: result
                .tiers
                .into_iter()
                .map(|t| AssetQuoteTier {
                    name: t.name,
                    rate_ppm: t.rate_ppm,
                    from_amount_msat: t.from_amount_msat,
                })
                .collect(),
        }))
    }

    async fn pay_asset_invoice(
        &self,
        request: Request<PayAssetInvoiceRequest>,
    ) -> Result<Response<PayAssetInvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let req = request.into_inner();
        let result = client
            .pay_asset_invoice(proto::cln::assetswap::v1::PayAssetInvoiceRequest {
                wrapped: req.wrapped,
                tier: req.tier,
                from_asset: req.from_asset,
                from_amount_msat: req.from_amount_msat,
            })
            .await?
            .into_inner();
        Ok(Response::new(PayAssetInvoiceResponse {
            status: normalized_pay_status(&result.status, &result.payment_preimage),
            payment_preimage: result.payment_preimage,
        }))
    }

    async fn get_asset_balances(
        &self,
        request: Request<GetAssetBalancesRequest>,
    ) -> Result<Response<GetAssetBalancesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let result = client
            .list_asset_balances(proto::cln::assetswap::v1::ListAssetBalancesRequest {})
            .await?
            .into_inner();
        Ok(Response::new(GetAssetBalancesResponse {
            asset_wallet_lbtc_msat: result.asset_wallet_lbtc_msat,
            balances: result
                .balances
                .into_iter()
                .map(|b| AssetBalance {
                    asset: b.asset,
                    channel_balance_msat: b.channel_balance_msat,
                    onchain_balance_msat: b.onchain_balance_msat,
                })
                .collect(),
        }))
    }

    async fn new_asset_address(
        &self,
        request: Request<NewAssetAddressRequest>,
    ) -> Result<Response<NewAssetAddressResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let result = client
            .new_asset_address(proto::cln::assetswap::v1::NewAssetAddressRequest {})
            .await?
            .into_inner();
        Ok(Response::new(NewAssetAddressResponse {
            address: result.address,
        }))
    }

    async fn get_faucet(
        &self,
        request: Request<GetFaucetRequest>,
    ) -> Result<Response<GetFaucetResponse>, Status> {
        let (record, channel) = self.resolver.resolve(&request).await?;
        let asset = request.into_inner().asset;
        let Some(faucet) = self.registry.faucet_asset(&asset).await.map_err(db_err)? else {
            return Ok(Response::new(GetFaucetResponse::default()));
        };
        let unlimited = self.faucet_exempt(&record, &channel).await?;
        let next_claim_at = match self
            .registry
            .last_faucet_claim(&record.id.to_string(), &asset)
            .await
            .map_err(db_err)?
        {
            Some(last) if !unlimited && last + faucet.interval_secs > unix_now() => {
                (last + faucet.interval_secs) as u64
            }
            _ => 0,
        };
        // Best effort: an unreadable balance just isn't shown.
        let balance = if asset == "lbtc" {
            faucet::lbtc_balance(&self.config.lbtc_faucet_url)
                .await
                .map(|sat| sat * 1000)
        } else if let Some(rpc) = &self.config.faucet_elements {
            faucet::asset_balance(rpc, &asset)
                .await
                .map(|u| u.saturating_mul(1000))
        } else {
            Err("no faucet wallet configured".to_string())
        };
        if let Err(e) = &balance {
            tracing::warn!(%asset, error = %e, "reading the faucet balance");
        }
        Ok(Response::new(GetFaucetResponse {
            enabled: true,
            amount_msat: Self::faucet_amount_msat(&faucet),
            balance_msat: balance.ok(),
            interval_secs: faucet.interval_secs as u64,
            next_claim_at,
            unlimited,
        }))
    }

    async fn claim_faucet(
        &self,
        request: Request<ClaimFaucetRequest>,
    ) -> Result<Response<ClaimFaucetResponse>, Status> {
        let (record, channel) = self.resolver.resolve(&request).await?;
        let asset = request.into_inner().asset;
        let faucet = self
            .registry
            .faucet_asset(&asset)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("no faucet for this asset"))?;
        if asset != "lbtc" && self.config.faucet_elements.is_none() {
            return Err(Status::failed_precondition(
                "the asset faucet wallet isn't configured",
            ));
        }
        let unlimited = self.faucet_exempt(&record, &channel).await?;
        let node = record.id.to_string();
        let now = unix_now();
        // Reserve first, pay second: two concurrent claims can't both pay.
        let previous = match self
            .registry
            .reserve_faucet_claim(&node, &asset, now, faucet.interval_secs, unlimited)
            .await
            .map_err(db_err)?
        {
            FaucetReservation::Reserved { previous } => previous,
            FaucetReservation::TooSoon { next_claim_at } => {
                return Err(Status::failed_precondition(format!(
                    "already claimed: next claim at {next_claim_at}"
                )));
            }
        };

        let payout = async {
            // To the caller's own node: its asset wallet for an issued
            // asset, CLN's wallet for L-BTC.
            if asset == "lbtc" {
                let address = NodeClient::new(channel.clone())
                    .new_addr(proto::cln::NewaddrRequest { addresstype: None })
                    .await?
                    .into_inner()
                    .bech32
                    .ok_or_else(|| Status::internal("newaddr returned no address"))?;
                let txid = faucet::send_lbtc(&self.config.lbtc_faucet_url, &address)
                    .await
                    .map_err(Status::unavailable)?;
                Ok::<_, Status>((txid, address))
            } else {
                let address = AssetSwapClient::new(self.resolver.assetswap_channel(&record).await?)
                    .new_asset_address(proto::cln::assetswap::v1::NewAssetAddressRequest {})
                    .await?
                    .into_inner()
                    .address;
                let rpc = self.config.faucet_elements.as_ref().expect("checked above");
                let txid =
                    faucet::send_asset(rpc, &asset, faucet.amount_base_units as u64, &address)
                        .await
                        .map_err(Status::unavailable)?;
                Ok((txid, address))
            }
        }
        .await;

        match payout {
            Ok((txid, address)) => {
                tracing::info!(%node, %asset, %txid, %address, "faucet claim paid");
                Ok(Response::new(ClaimFaucetResponse {
                    txid,
                    amount_msat: Self::faucet_amount_msat(&faucet),
                    address,
                    next_claim_at: if unlimited {
                        0
                    } else {
                        (now + faucet.interval_secs) as u64
                    },
                }))
            }
            Err(status) => {
                tracing::warn!(%node, %asset, error = %status.message(), "faucet claim failed");
                // Nothing was paid: the node may try again right away.
                if let Err(e) = self
                    .registry
                    .restore_faucet_claim(&node, &asset, previous)
                    .await
                {
                    tracing::error!(%node, %asset, error = %e, "restoring the faucet claim");
                }
                Err(status)
            }
        }
    }

    async fn list_asset_transactions(
        &self,
        request: Request<ListAssetTransactionsRequest>,
    ) -> Result<Response<ListAssetTransactionsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let result = client
            .list_asset_transactions(proto::cln::assetswap::v1::ListAssetTransactionsRequest {})
            .await?
            .into_inner();
        Ok(Response::new(ListAssetTransactionsResponse {
            transactions: result
                .transactions
                .into_iter()
                .map(|t| AssetWalletTx {
                    txid: t.txid,
                    blockheight: t.blockheight,
                    time: t.time,
                    fee_msat: t.fee_msat,
                    outputs: t
                        .outputs
                        .into_iter()
                        .map(|o| AssetTxOutput {
                            asset: o.asset,
                            amount_msat: o.amount_msat,
                            address: o.address,
                        })
                        .collect(),
                    amounts: t
                        .amounts
                        .into_iter()
                        .map(|a| AssetTxAmount {
                            asset: a.asset,
                            amount_msat: a.amount_msat,
                        })
                        .collect(),
                })
                .collect(),
        }))
    }

    async fn list_asset_utxos(
        &self,
        request: Request<ListAssetUtxosRequest>,
    ) -> Result<Response<ListAssetUtxosResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let result = client
            .list_asset_utxos(proto::cln::assetswap::v1::ListAssetUtxosRequest {})
            .await?
            .into_inner();
        Ok(Response::new(ListAssetUtxosResponse {
            utxos: result
                .utxos
                .into_iter()
                .map(|u| AssetUtxo {
                    txid: u.txid,
                    vout: u.vout,
                    asset: u.asset,
                    amount_msat: u.amount_msat,
                    address: u.address,
                    confirmations: u.confirmations,
                })
                .collect(),
        }))
    }

    async fn send_asset(
        &self,
        request: Request<SendAssetRequest>,
    ) -> Result<Response<SendAssetResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let req = request.into_inner();
        let result = client
            .send_asset(proto::cln::assetswap::v1::SendAssetRequest {
                address: req.address,
                asset: req.asset,
                amount_msat: req.amount_msat,
            })
            .await?
            .into_inner();
        Ok(Response::new(SendAssetResponse { txid: result.txid }))
    }

    async fn open_asset_channel(
        &self,
        request: Request<OpenAssetChannelRequest>,
    ) -> Result<Response<OpenAssetChannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        let req = request.into_inner();
        let result = client
            .open_asset_channel(proto::cln::assetswap::v1::OpenAssetChannelRequest {
                peer_id: req.peer_id,
                asset: req.asset,
                amount_msat: req.amount_msat,
                fee_reserve_sat: req.fee_reserve_sat,
                announce: req.announce,
                dual_fund: req.dual_fund,
            })
            .await?
            .into_inner();
        Ok(Response::new(OpenAssetChannelResponse {
            txid: result.txid,
            channel_id: result.channel_id,
        }))
    }

    async fn get_swap_service(
        &self,
        _request: Request<GetSwapServiceRequest>,
    ) -> Result<Response<GetSwapServiceResponse>, Status> {
        let (node_id, addr) = self
            .registry
            .swap_service()
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?
            .unzip();
        Ok(Response::new(GetSwapServiceResponse { node_id, addr }))
    }
}

/// payassetinvoice answers in two shapes: a swap returns waitsendpay's
/// result (with `status`), but a direct payment in the invoice's own asset
/// returns xpay's, which has no `status` at all - xpay only returns on
/// success. Clients key off `status == "complete"`, so a direct payment
/// that went through must say so too.
fn normalized_pay_status(status: &str, payment_preimage: &str) -> String {
    if status.is_empty() && !payment_preimage.is_empty() {
        "complete".to_string()
    } else {
        status.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::normalized_pay_status;

    #[test]
    fn direct_payment_with_preimage_is_complete() {
        assert_eq!(normalized_pay_status("", "ab12"), "complete");
    }

    #[test]
    fn swap_status_passes_through() {
        assert_eq!(normalized_pay_status("complete", "ab12"), "complete");
        assert_eq!(normalized_pay_status("pending", ""), "pending");
    }

    #[test]
    fn no_status_and_no_preimage_stays_empty() {
        assert_eq!(normalized_pay_status("", ""), "");
    }
}
