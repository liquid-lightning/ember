//! Testnet faucet settings (`faucet_assets`, `faucet_exempt_nodes`): written
//! straight to the database, like the price pairs - ember-server reads them
//! on every faucet request.

use domain::registry::{FaucetAsset, Registry};

use crate::client::CliError;

async fn registry(database_url: &str) -> Result<Registry, CliError> {
    let registry = Registry::connect(database_url).await?;
    registry.migrate().await?;
    Ok(registry)
}

/// "90", "90s", "30m", "24h", "7d" -> seconds.
fn parse_interval(raw: &str) -> Result<i64, CliError> {
    let raw = raw.trim();
    let (digits, mult) = match raw.chars().last() {
        Some('s') => (&raw[..raw.len() - 1], 1),
        Some('m') => (&raw[..raw.len() - 1], 60),
        Some('h') => (&raw[..raw.len() - 1], 3_600),
        Some('d') => (&raw[..raw.len() - 1], 86_400),
        _ => (raw, 1),
    };
    let n: i64 = digits
        .parse()
        .map_err(|_| format!("--interval {raw:?}: expected e.g. 90s, 30m, 24h or 7d"))?;
    n.checked_mul(mult)
        .filter(|s| *s >= 0)
        .ok_or_else(|| format!("--interval {raw:?} is out of range").into())
}

/// "10" / "0.5" whole units -> base units at `precision` decimals.
fn parse_amount(raw: &str, precision: u32) -> Result<i64, CliError> {
    let raw = raw.trim();
    let (int, frac) = raw.split_once('.').unwrap_or((raw, ""));
    let digits_ok = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() && frac.is_empty() || !digits_ok(int) || !digits_ok(frac) {
        return Err(format!("--amount {raw:?}: expected a number like 10 or 0.5").into());
    }
    if frac.len() > precision as usize {
        return Err(format!("--amount {raw:?} has more than {precision} decimals").into());
    }
    let scaled = format!("{int}{frac:0<width$}", width = precision as usize);
    let units: i64 = scaled
        .trim_start_matches('0')
        .parse()
        .or_else(|e| {
            if scaled.trim_start_matches('0').is_empty() {
                Ok(0)
            } else {
                Err(e)
            }
        })
        .map_err(|_| format!("--amount {raw:?} is out of range"))?;
    if units == 0 {
        return Err("--amount must be greater than 0".into());
    }
    Ok(units)
}

fn format_interval(secs: i64) -> String {
    match secs {
        s if s > 0 && s % 86_400 == 0 => format!("{}d", s / 86_400),
        s if s > 0 && s % 3_600 == 0 => format!("{}h", s / 3_600),
        s if s > 0 && s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

pub async fn set_faucet(
    database_url: &str,
    asset: &str,
    amount: Option<&str>,
    precision: u32,
    interval: &str,
) -> Result<(), CliError> {
    let interval_secs = parse_interval(interval)?;
    let amount_base_units = match (asset, amount) {
        ("lbtc", _) => 0, // liquidtestnet.com sends its own fixed amount
        (_, Some(a)) => parse_amount(a, precision)?,
        (_, None) => return Err("--amount is required for an issued asset".into()),
    };
    registry(database_url)
        .await?
        .set_faucet_asset(&FaucetAsset {
            asset: asset.to_string(),
            amount_base_units,
            interval_secs,
        })
        .await?;
    if asset == "lbtc" {
        println!(
            "faucet set: lbtc (100 000 sats from liquidtestnet.com) every {}",
            format_interval(interval_secs)
        );
    } else {
        println!(
            "faucet set: {asset} {amount_base_units} base units per claim every {}",
            format_interval(interval_secs)
        );
    }
    Ok(())
}

pub async fn delete_faucet(database_url: &str, asset: &str) -> Result<(), CliError> {
    if registry(database_url)
        .await?
        .delete_faucet_asset(asset)
        .await?
    {
        println!("faucet for {asset} deleted");
    } else {
        println!("no faucet for {asset}");
    }
    Ok(())
}

pub async fn list_faucets(database_url: &str) -> Result<(), CliError> {
    let faucets = registry(database_url).await?.list_faucet_assets().await?;
    if faucets.is_empty() {
        println!("no faucets configured");
    }
    for f in faucets {
        let amount = if f.asset == "lbtc" {
            "100000 sats (liquidtestnet.com)".to_string()
        } else {
            format!("{} base units", f.amount_base_units)
        };
        println!(
            "{}  {amount}  every {}",
            f.asset,
            format_interval(f.interval_secs)
        );
    }
    Ok(())
}

pub async fn add_exempt(database_url: &str, node_id: &str) -> Result<(), CliError> {
    if registry(database_url)
        .await?
        .add_faucet_exempt(node_id)
        .await?
    {
        println!("{node_id} is now exempt from the faucet cooldown");
    } else {
        println!("{node_id} was already exempt");
    }
    Ok(())
}

pub async fn remove_exempt(database_url: &str, node_id: &str) -> Result<(), CliError> {
    if registry(database_url)
        .await?
        .remove_faucet_exempt(node_id)
        .await?
    {
        println!("{node_id} is back under the faucet cooldown");
    } else {
        println!("{node_id} wasn't exempt");
    }
    Ok(())
}

pub async fn list_exempt(database_url: &str) -> Result<(), CliError> {
    let nodes = registry(database_url).await?.list_faucet_exempt().await?;
    if nodes.is_empty() {
        println!("no nodes exempt from the faucet cooldown");
    }
    for n in nodes {
        println!("{n}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals() {
        assert_eq!(parse_interval("90").unwrap(), 90);
        assert_eq!(parse_interval("30m").unwrap(), 1_800);
        assert_eq!(parse_interval("24h").unwrap(), 86_400);
        assert_eq!(parse_interval("7d").unwrap(), 604_800);
        assert!(parse_interval("soon").is_err());
        assert_eq!(format_interval(86_400), "1d");
        assert_eq!(format_interval(90), "90s");
    }

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("10", 8).unwrap(), 1_000_000_000);
        assert_eq!(parse_amount("0.5", 8).unwrap(), 50_000_000);
        assert_eq!(parse_amount("1.00000001", 8).unwrap(), 100_000_001);
        assert_eq!(parse_amount("3", 0).unwrap(), 3);
        assert!(parse_amount("0.123", 2).is_err());
        assert!(parse_amount("0", 8).is_err());
        assert!(parse_amount("abc", 8).is_err());
    }
}
