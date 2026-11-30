//! Testnet faucet payouts for `AssetsService::claim_faucet`/`get_faucet`:
//! issued assets from ember's own elementsd faucet wallet, L-BTC from
//! liquidtestnet.com (Liquid testnet's public faucet, which always sends
//! its own fixed amount).

use serde_json::{json, Value};

use crate::config::ElementsRpcConfig;

/// What liquidtestnet.com sends per `action=lbtc` request (its faucet.py:
/// `amount = 100000`).
pub const LBTC_FAUCET_AMOUNT_SAT: u64 = 100_000;

const COIN: u64 = 100_000_000;

/// elementsd's decimal amount string for `base_units` - always 8
/// decimals on the RPC, whatever the asset's own display precision.
fn coins(base_units: u64) -> String {
    format!("{}.{:08}", base_units / COIN, base_units % COIN)
}

/// elementsd's decimal amount (a JSON number) -> base units.
fn base_units(amount: &Value) -> Option<u64> {
    // Through the decimal string, not f64 maths, so 0.1 doesn't become
    // 9999999.
    let s = amount.to_string();
    if s.contains(['e', 'E']) {
        // Tiny amounts serialise in exponent form (1e-8): round via f64.
        return amount
            .as_f64()
            .filter(|f| *f >= 0.0)
            .map(|f| (f * COIN as f64).round() as u64);
    }
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let frac = format!("{:0<8}", frac.get(..frac.len().min(8))?);
    Some(int.parse::<u64>().ok()? * COIN + frac.parse::<u64>().ok()?)
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("building the faucet's HTTP client")
}

async fn elements_call(
    rpc: &ElementsRpcConfig,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let url = format!("{}/wallet/{}", rpc.url.trim_end_matches('/'), rpc.wallet);
    let resp = http()
        .post(url)
        .basic_auth(&rpc.user, Some(&rpc.password))
        .json(&json!({"jsonrpc": "1.0", "id": "ember-faucet", "method": method, "params": params}))
        .send()
        .await
        .map_err(|e| format!("elementsd {method}: {e}"))?;
    // elementsd answers RPC errors with a 4xx/5xx status and a JSON body.
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("elementsd {method}: {e}"))?;
    match body.get("error") {
        Some(err) if !err.is_null() => Err(format!(
            "elementsd {method}: {}",
            err.get("message")
                .and_then(Value::as_str)
                .unwrap_or("error")
        )),
        _ => Ok(body.get("result").cloned().unwrap_or(Value::Null)),
    }
}

/// Sends `base_units` of `asset` from the faucet wallet to `address`;
/// returns the txid.
pub async fn send_asset(
    rpc: &ElementsRpcConfig,
    asset: &str,
    base_units: u64,
    address: &str,
) -> Result<String, String> {
    // sendtoaddress address amount comment comment_to subtractfeefromamount
    //               replaceable conf_target estimate_mode avoid_reuse assetlabel
    let txid = elements_call(
        rpc,
        "sendtoaddress",
        json!([
            address,
            coins(base_units),
            "",
            "",
            false,
            false,
            null,
            null,
            null,
            asset
        ]),
    )
    .await?;
    txid.as_str()
        .map(str::to_string)
        .ok_or_else(|| "elementsd sendtoaddress returned no txid".to_string())
}

/// What the faucet wallet holds of `asset`, in base units (unconfirmed
/// included - a payout's own change counts).
pub async fn asset_balance(rpc: &ElementsRpcConfig, asset: &str) -> Result<u64, String> {
    // getbalance dummy minconf include_watchonly avoid_reuse assetlabel
    let balance = elements_call(rpc, "getbalance", json!(["*", 0, false, false, asset])).await?;
    base_units(&balance).ok_or_else(|| format!("elementsd getbalance: unexpected {balance}"))
}

/// Asks liquidtestnet.com for its L-BTC to `address`; returns the txid.
pub async fn send_lbtc(faucet_url: &str, address: &str) -> Result<String, String> {
    let body: Value = http()
        .get(faucet_url)
        .query(&[("address", address), ("action", "lbtc")])
        .send()
        .await
        .map_err(|e| format!("L-BTC faucet: {e}"))?
        .json()
        .await
        .map_err(|e| format!("L-BTC faucet: {e}"))?;
    // Success carries a txid; failures don't, with the reason in "error"
    // (e.g. rate_limit_exceeded) or "result" (e.g. "Error" for a bad
    // address) - always HTTP 200.
    if let Some(txid) = body.get("txid").and_then(Value::as_str) {
        return Ok(txid.to_string());
    }
    let reason = body
        .get("error")
        .or_else(|| body.get("result"))
        .and_then(Value::as_str)
        .unwrap_or("no txid in the response");
    Err(format!("L-BTC faucet: {reason}"))
}

/// What liquidtestnet.com's L-BTC faucet still holds, in sats.
pub async fn lbtc_balance(faucet_url: &str) -> Result<u64, String> {
    let body: Value = http()
        .get(faucet_url)
        .send()
        .await
        .map_err(|e| format!("L-BTC faucet: {e}"))?
        .json()
        .await
        .map_err(|e| format!("L-BTC faucet: {e}"))?;
    body.get("balance")
        .and_then(Value::as_u64)
        .ok_or_else(|| "L-BTC faucet: no balance in the response".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coins_and_base_units_round_trip() {
        assert_eq!(coins(1), "0.00000001");
        assert_eq!(coins(150_000_000), "1.50000000");
        assert_eq!(base_units(&json!(1.5)), Some(150_000_000));
        assert_eq!(base_units(&json!(0.1)), Some(10_000_000));
        assert_eq!(base_units(&json!(0)), Some(0));
        assert_eq!(base_units(&json!(0.00000001)), Some(1));
        assert_eq!(
            base_units(&json!(20999999.99979)),
            Some(2_099_999_999_979_000)
        );
    }
}
