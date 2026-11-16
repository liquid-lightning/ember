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
    AssetBalance, AssetInvoiceRequest, AssetInvoiceResponse, ListAssetBalancesRequest,
    ListAssetBalancesResponse, PayAssetInvoiceRequest, PayAssetInvoiceResponse,
    QuoteAssetInvoiceRequest, QuoteAssetInvoiceResponse, QuoteAssetTier,
};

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
        let params = serde_json::json!({ "assetinvoice": req.wrapped });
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
        let balances = result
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
                onchain_balance_msat: b
                    .get("onchain_balance_msat")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default(),
            })
            .collect();
        Ok(tonic::Response::new(ListAssetBalancesResponse { balances }))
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
