// Appended to cln-grpc/src/server.rs at image-build time (see
// infra/images/cln/Dockerfile) rather than inserted as a new module, so it
// can reuse `Server`'s own private `rpc_path` field directly, the same way
// every method already in this file does.
//
// AssetInvoice/QuoteAssetInvoice/PayAssetInvoice aren't CLN's own RPCs -
// they're assetswap-plugin's (plugins/assetswap-plugin), reached the same
// way the plugin itself reaches pricetiers-plugin: `ClnRpc::call_raw`, not
// `call_typed`, since there's no generated Rust struct for a
// plugin-registered method. Values are extracted from the raw JSON result
// defensively (serde_json::Value, not a typed struct) rather than assumed,
// since `payassetinvoice`'s result is really CLN's own `WaitsendpayResponse`
// shape and this file has no visibility into exactly how its `status`/
// `payment_preimage` fields serialize.

use crate::pb::assetswap::asset_swap_server::AssetSwap;
use crate::pb::assetswap::{
    AssetBalance, AssetInvoiceRequest, AssetInvoiceResponse, AssetUtxo, ListAssetBalancesRequest,
    ListAssetBalancesResponse, ListAssetUtxosRequest, ListAssetUtxosResponse,
    AssetTxAmount, AssetTxOutput, AssetWalletTx, ListAssetTransactionsRequest, ListAssetTransactionsResponse, NewAssetAddressRequest, NewAssetAddressResponse,
    OpenAssetChannelRequest, OpenAssetChannelResponse, PayAssetInvoiceRequest,
    PayAssetInvoiceResponse, QuoteAssetInvoiceRequest, QuoteAssetInvoiceResponse,
    QuoteAssetTier, SendAssetRequest, SendAssetResponse,
};

/// elementsd's label for the chain's own asset in `getbalances` (and so in
/// assetchan-funds): L-BTC is "bitcoin" there, every other asset its id.
const ELEMENTS_LBTC_LABEL: &str = "bitcoin";

fn internal_status(method: &str, e: impl std::fmt::Display) -> Status {
    Status::new(Code::Internal, format!("calling {method}: {e}"))
}

#[tonic::async_trait]
impl AssetSwap for Server {
    async fn asset_invoice(
        &self,
        request: tonic::Request<AssetInvoiceRequest>,
    ) -> Result<tonic::Response<AssetInvoiceResponse>, tonic::Status> {
        let req = request.into_inner();
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let params = serde_json::json!({
            "amount_msat": req.amount_msat,
            "label": req.label,
            "description": req.description,
            "asset": req.asset,
        });
        let result: serde_json::Value = rpc
            .call_raw("assetinvoice", &params)
            .await
            .map_err(|e| internal_status("assetinvoice", e))?;
        let wrapped = result
            .get("assetinvoice")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| internal_status("assetinvoice", "no assetinvoice field in result"))?
            .to_string();
        Ok(tonic::Response::new(AssetInvoiceResponse { wrapped }))
    }

    async fn quote_asset_invoice(
        &self,
        request: tonic::Request<QuoteAssetInvoiceRequest>,
    ) -> Result<tonic::Response<QuoteAssetInvoiceResponse>, tonic::Status> {
        let req = request.into_inner();
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let mut params = serde_json::json!({ "assetinvoice": req.wrapped });
        if let Some(from_asset) = req.from_asset {
            params["from_asset"] = serde_json::Value::String(from_asset);
        }
        let result: serde_json::Value = rpc
            .call_raw("quoteassetinvoice", &params)
            .await
            .map_err(|e| internal_status("quoteassetinvoice", e))?;
        Ok(tonic::Response::new(quote_response_from_json(&result)))
    }

    async fn pay_asset_invoice(
        &self,
        request: tonic::Request<PayAssetInvoiceRequest>,
    ) -> Result<tonic::Response<PayAssetInvoiceResponse>, tonic::Status> {
        let req = request.into_inner();
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let mut params = serde_json::json!({ "assetinvoice": req.wrapped });
        let obj = params.as_object_mut().expect("object literal above");
        if let Some(tier) = req.tier {
            obj.insert("tier".to_string(), serde_json::Value::String(tier));
        }
        if let Some(from_asset) = req.from_asset {
            obj.insert(
                "from_asset".to_string(),
                serde_json::Value::String(from_asset),
            );
        }
        if let Some(from_amount_msat) = req.from_amount_msat {
            obj.insert(
                "from_amount_msat".to_string(),
                serde_json::Value::Number(from_amount_msat.into()),
            );
        }
        let result: serde_json::Value = rpc
            .call_raw("payassetinvoice", &params)
            .await
            .map_err(|e| internal_status("payassetinvoice", e))?;
        let payment_preimage = result
            .get("payment_preimage")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let status = result
            .get("status")
            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
            .unwrap_or_default();
        Ok(tonic::Response::new(PayAssetInvoiceResponse {
            payment_preimage,
            status,
        }))
    }

    async fn list_asset_balances(
        &self,
        _request: tonic::Request<ListAssetBalancesRequest>,
    ) -> Result<tonic::Response<ListAssetBalancesResponse>, tonic::Status> {
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let result: serde_json::Value = rpc
            .call_raw("assetbalances", &serde_json::json!({}))
            .await
            .map_err(|e| internal_status("assetbalances", e))?;
        let mut balances: Vec<AssetBalance> = result
            .get("balances")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .map(|b| AssetBalance {
                asset: b.get("asset").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                channel_balance_msat: b
                    .get("channel_balance_msat")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default(),
                // Filled in from the asset wallet below - assetbalances
                // only knows channels.
                onchain_balance_msat: 0,
            })
            .collect();

        // The node's elementsd asset wallet (assetchan.py). Missing when
        // assetchan.py isn't loaded (no ASSETCHAN_ASSETS) - then there is
        // no asset wallet, and channel balances alone are the answer.
        let mut asset_wallet_lbtc_msat = 0;
        if let Ok(funds) = rpc
            .call_raw::<serde_json::Value, _>("assetchan-funds", &serde_json::json!({ "channels": false }))
            .await
        {
            let held = funds.get("elements").and_then(serde_json::Value::as_object);
            for (name, units) in held.into_iter().flatten() {
                let msat = units.as_u64().unwrap_or_default().saturating_mul(1000);
                if name == ELEMENTS_LBTC_LABEL {
                    asset_wallet_lbtc_msat = msat;
                    continue;
                }
                match balances.iter_mut().find(|b| &b.asset == name) {
                    Some(b) => b.onchain_balance_msat = msat,
                    None => balances.push(AssetBalance {
                        asset: name.clone(),
                        channel_balance_msat: 0,
                        onchain_balance_msat: msat,
                    }),
                }
            }
        }
        Ok(tonic::Response::new(ListAssetBalancesResponse {
            balances,
            asset_wallet_lbtc_msat,
        }))
    }

    async fn new_asset_address(
        &self,
        _request: tonic::Request<NewAssetAddressRequest>,
    ) -> Result<tonic::Response<NewAssetAddressResponse>, tonic::Status> {
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let result: serde_json::Value = rpc
            .call_raw("assetchan-newaddr", &serde_json::json!({}))
            .await
            .map_err(|e| internal_status("assetchan-newaddr", e))?;
        let address = result
            .get("address")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| internal_status("assetchan-newaddr", "no address in result"))?
            .to_string();
        Ok(tonic::Response::new(NewAssetAddressResponse { address }))
    }

    async fn send_asset(
        &self,
        request: tonic::Request<SendAssetRequest>,
    ) -> Result<tonic::Response<SendAssetResponse>, tonic::Status> {
        let req = request.into_inner();
        let units = whole_units(req.amount_msat)?;
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let params = serde_json::json!({ "addr": req.address, "asset": req.asset, "amount": units });
        let result: serde_json::Value = rpc
            .call_raw("assetchan-send", &params)
            .await
            .map_err(|e| internal_status("assetchan-send", e))?;
        let txid = result
            .get("txid")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| internal_status("assetchan-send", "no txid in result"))?
            .to_string();
        Ok(tonic::Response::new(SendAssetResponse { txid }))
    }

    async fn open_asset_channel(
        &self,
        request: tonic::Request<OpenAssetChannelRequest>,
    ) -> Result<tonic::Response<OpenAssetChannelResponse>, tonic::Status> {
        let req = request.into_inner();
        let units = whole_units(req.amount_msat)?;
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let mut params = serde_json::json!({
            "id": req.peer_id,
            "amount": units,
            "asset": req.asset,
            "announce": req.announce,
        });
        // Only when asked: an assetchan.py without dual funding doesn't
        // know the parameter.
        if req.dual_fund {
            params
                .as_object_mut()
                .expect("object literal above")
                .insert("dual_fund".to_string(), serde_json::Value::Bool(true));
        }
        if let Some(reserve) = req.fee_reserve_sat {
            params
                .as_object_mut()
                .expect("object literal above")
                .insert("fee_reserve".to_string(), serde_json::Value::Number(reserve.into()));
        }
        let result: serde_json::Value = rpc
            .call_raw("assetchan-open", &params)
            .await
            .map_err(|e| internal_status("assetchan-open", e))?;
        let field = |name: &str| {
            result
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        Ok(tonic::Response::new(OpenAssetChannelResponse {
            txid: field("txid"),
            channel_id: field("channel_id"),
        }))
    }

    async fn list_asset_utxos(
        &self,
        _request: tonic::Request<ListAssetUtxosRequest>,
    ) -> Result<tonic::Response<ListAssetUtxosResponse>, tonic::Status> {
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let result: serde_json::Value = rpc
            .call_raw("assetchan-listunspent", &serde_json::json!({}))
            .await
            .map_err(|e| internal_status("assetchan-listunspent", e))?;
        let str_of = |u: &serde_json::Value, k: &str| {
            u.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
        };
        let u64_of = |u: &serde_json::Value, k: &str| {
            u.get(k).and_then(serde_json::Value::as_u64).unwrap_or_default()
        };
        let utxos = result
            .get("utxos")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .map(|u| AssetUtxo {
                txid: str_of(u, "txid"),
                vout: u64_of(u, "vout") as u32,
                asset: str_of(u, "asset"),
                amount_msat: u64_of(u, "amount").saturating_mul(1000),
                address: str_of(u, "address"),
                confirmations: u64_of(u, "confirmations") as u32,
            })
            .collect();
        Ok(tonic::Response::new(ListAssetUtxosResponse { utxos }))
    }


    async fn list_asset_transactions(
        &self,
        _request: tonic::Request<ListAssetTransactionsRequest>,
    ) -> Result<tonic::Response<ListAssetTransactionsResponse>, tonic::Status> {
        let mut rpc = ClnRpc::new(&self.rpc_path)
            .await
            .map_err(|e| Status::new(Code::Internal, e.to_string()))?;
        let result: serde_json::Value = rpc
            .call_raw("assetchan-listtransactions", &serde_json::json!({}))
            .await
            .map_err(|e| internal_status("assetchan-listtransactions", e))?;
        let transactions = result
            .get("transactions")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .map(|t| AssetWalletTx {
                txid: t.get("txid").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                blockheight: t.get("blockheight").and_then(serde_json::Value::as_u64).unwrap_or_default() as u32,
                time: t.get("time").and_then(serde_json::Value::as_u64).unwrap_or_default(),
                fee_msat: t
                    .get("fee")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default()
                    .saturating_mul(1000),
                outputs: t
                    .get("outputs")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|o| AssetTxOutput {
                        asset: o.get("asset").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                        amount_msat: o
                            .get("amount")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or_default()
                            .saturating_mul(1000),
                        address: o.get("address").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                    })
                    .collect(),
                amounts: t
                    .get("amounts")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|a| AssetTxAmount {
                        asset: a.get("asset").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                        amount_msat: a
                            .get("amount")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or_default()
                            .saturating_mul(1000),
                    })
                    .collect(),
            })
            .collect();
        Ok(tonic::Response::new(ListAssetTransactionsResponse { transactions }))
    }

}

fn quote_response_from_json(result: &serde_json::Value) -> QuoteAssetInvoiceResponse {
    let tiers = result
        .get("tiers")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| QuoteAssetTier {
            name: t.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
            rate_ppm: t.get("rate_ppm").and_then(serde_json::Value::as_u64).unwrap_or_default(),
            from_amount_msat: t
                .get("from_amount_msat")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_default(),
        })
        .collect();
    QuoteAssetInvoiceResponse {
        from_asset: result
            .get("from_asset")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        rate_ppm: result.get("rate_ppm").and_then(serde_json::Value::as_u64).unwrap_or_default(),
        fee_base_msat: result
            .get("fee_base_msat")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_default(),
        tiers,
    }
}

/// assetchan.py counts in the asset's base units; the wire (and every
/// amount_msat here) uses 1000 msat per unit, so a fraction of a unit
/// can't be sent.
fn whole_units(amount_msat: u64) -> Result<u64, Status> {
    if amount_msat == 0 || amount_msat % 1000 != 0 {
        return Err(Status::new(
            Code::InvalidArgument,
            format!("amount_msat {amount_msat} is not a positive whole number of asset units (1000 msat each)"),
        ));
    }
    Ok(amount_msat / 1000)
}
