use std::path::Path;

use proto::ember::scheduler::v1::scheduler_client::SchedulerClient;
use proto::ember::scheduler::v1::{
    ChallengeRequest, DeleteNodeRequest, ListNodesRequest, NodeInfoRequest, RecoveryRequest,
    RegistrationRequest,
};
use tonic::transport::Channel;
use tonic::Request;

use crate::client::{authed, CliError};

pub async fn gen_app_cert(
    database_url: &str,
    out_cert: &Path,
    out_key: &Path,
) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    let ca = registry.load_or_create_ca().await?;
    let app_cert = ca.issue_app_cert()?;

    std::fs::write(out_cert, &app_cert.cert_pem)?;
    std::fs::write(out_key, &app_cert.key_pem)?;
    println!("wrote {} and {}", out_cert.display(), out_key.display());
    println!(
        "copy both into ember-client/.resources/tls/ (see VENDORED.md there) \
         and ember/ember-client's CA pem (ca.cert_pem()) for pinning"
    );
    Ok(())
}

pub async fn gen_swap_certs(
    database_url: &str,
    service: &str,
    namespace: &str,
    secret_name: &str,
) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    let ca = registry.load_or_create_ca().await?;
    let server = ca.issue_service_server_cert(service, namespace)?;
    // wakeup-plugin's identity for ember-server's Wake service.
    let waker = ca.issue_swap_waker_cert()?;
    print!(
        "{}",
        swap_certs_secret_yaml(
            secret_name,
            namespace,
            &[
                ("ca.pem", ca.ca_cert_pem()),
                ("ca-key.pem", ca.ca_key_pem()),
                ("server.pem", &server.cert_pem),
                ("server-key.pem", &server.key_pem),
                ("wake-client.pem", &waker.cert_pem),
                ("wake-client-key.pem", &waker.key_pem),
            ],
        )
    );
    eprintln!(
        "printed Secret {namespace}/{secret_name} for {service}.{namespace}.svc.cluster.local; \
         apply it, then restart the swap node: kubectl rollout restart statefulset/{service} -n {namespace}"
    );
    Ok(())
}

/// A Secret manifest with each PEM as a YAML literal block under
/// `stringData`. PEM text is plain ASCII lines, so no escaping is needed.
fn swap_certs_secret_yaml(name: &str, namespace: &str, files: &[(&str, &str)]) -> String {
    let mut out = format!(
        "apiVersion: v1\nkind: Secret\nmetadata:\n  name: {name}\n  namespace: {namespace}\ntype: Opaque\nstringData:\n"
    );
    for (file, pem) in files {
        out.push_str(&format!("  {file}: |\n"));
        for line in pem.trim_end().lines() {
            out.push_str(&format!("    {line}\n"));
        }
    }
    out
}

pub async fn set_idle_timeout(database_url: &str, seconds: i32) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    registry.set_idle_timeout(seconds).await?;
    println!("idle timeout set to {seconds}s");
    Ok(())
}

pub async fn set_max_nodes(database_url: &str, count: i32) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    registry.set_max_nodes(count).await?;
    println!("max nodes set to {count}");
    Ok(())
}

pub async fn set_swap_service(
    database_url: &str,
    node_id: Option<String>,
    addr: Option<String>,
) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    registry
        .set_swap_service(node_id.clone(), addr.clone())
        .await?;
    match (node_id, addr) {
        (Some(node_id), Some(addr)) => println!("swap service set to {node_id}@{addr}"),
        _ => println!("swap service cleared (unconfigured)"),
    }
    Ok(())
}

pub async fn set_price_pair(
    database_url: &str,
    from_asset: &str,
    to_asset: &str,
    rate_ppm: u64,
    fee_base_msat: u64,
    one_way: bool,
) -> Result<(), CliError> {
    if rate_ppm == 0 {
        return Err("--rate-ppm must be greater than 0".into());
    }
    if from_asset == to_asset {
        return Err("--from-asset and --to-asset must differ".into());
    }
    let pair = domain::registry::PricePair {
        from_asset: from_asset.to_string(),
        to_asset: to_asset.to_string(),
        rate_ppm: i64::try_from(rate_ppm).map_err(|_| "--rate-ppm is too large")?,
        fee_base_msat: i64::try_from(fee_base_msat).map_err(|_| "--fee-base-msat is too large")?,
    };
    let mut pairs = vec![pair.clone()];
    if !one_way {
        pairs.push(
            pair.reverse()
                .ok_or("the reverse pair's rate or fee doesn't fit")?,
        );
    }
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    registry.set_price_pairs(&pairs).await?;
    for p in &pairs {
        println!(
            "price pair set: {} -> {} at {} ppm + {} msat",
            p.from_asset, p.to_asset, p.rate_ppm, p.fee_base_msat
        );
    }
    if let [_, reverse] = pairs.as_slice() {
        // Rounding up to a whole ppm costs precision when the reverse rate
        // is small: say so rather than silently quoting a different price.
        let exact = 1e12 / rate_ppm as f64;
        let off = (reverse.rate_ppm as f64 - exact) / exact * 100.0;
        if off >= 0.5 {
            println!(
                "warning: the reverse rate is {off:.1}% above the exact {exact:.3} ppm \
                 (rate_ppm is a whole number)"
            );
        }
    }
    Ok(())
}

pub async fn delete_price_pair(
    database_url: &str,
    from_asset: &str,
    to_asset: &str,
    one_way: bool,
) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    let mut directions = vec![(from_asset, to_asset)];
    if !one_way {
        directions.push((to_asset, from_asset));
    }
    for (from, to) in directions {
        if registry.delete_price_pair(from, to).await? {
            println!("price pair {from} -> {to} deleted");
        } else {
            println!("no price pair {from} -> {to}");
        }
    }
    Ok(())
}

pub async fn list_price_pairs(database_url: &str) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    let pairs = registry.list_price_pairs().await?;
    if pairs.is_empty() {
        println!("no price pairs configured");
    }
    for p in pairs {
        println!(
            "{} -> {}  rate_ppm={} fee_base_msat={}",
            p.from_asset, p.to_asset, p.rate_ppm, p.fee_base_msat
        );
    }
    Ok(())
}

pub async fn get_challenge(channel: Channel) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    // No real node_id to hand in from this CLI (see the note on
    // register/recover below) - a placeholder is enough to see the shape
    // of the response.
    let request = Request::new(ChallengeRequest {
        node_id: vec![0u8; 33],
    });
    println!("{:#?}", client.get_challenge(request).await?.into_inner());
    Ok(())
}

/// NOTE: ember-server's public listener now requires mTLS with a cert
/// chaining to its CA for every call (see `bin/server/src/main.rs`), and
/// `Register`/`Recover` verify a real challenge signature (see
/// `domain::auth`). This CLI doesn't carry the client-cert / signing
/// machinery `ember-client` has (see its `auth` module) — these two
/// commands are a known gap, left for a follow-up that gives the CLI the
/// same identity material (e.g. by depending on `ember-client` directly).
pub async fn register(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    let request = authed(
        RegistrationRequest {
            network: String::new(),
            challenge: Vec::new(),
            signature: Vec::new(),
            csr: Vec::new(),
            invite_code: String::new(),
            node_id: Vec::new(),
            mnemonic: String::new(),
        },
        user_id,
    )?;
    println!("{:#?}", client.register(request).await?.into_inner());
    Ok(())
}

pub async fn recover(
    channel: Channel,
    user_id: &Option<String>,
    mnemonic: String,
) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    let request = authed(
        RecoveryRequest {
            mnemonic,
            challenge: Vec::new(),
            signature: Vec::new(),
            csr: Vec::new(),
            node_id: Vec::new(),
        },
        user_id,
    )?;
    println!("{:#?}", client.recover(request).await?.into_inner());
    Ok(())
}

pub async fn node_info(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    let request = Request::new(NodeInfoRequest { node_id });
    println!("{:#?}", client.get_node_info(request).await?.into_inner());
    Ok(())
}

pub async fn list_nodes(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    let request = authed(ListNodesRequest {}, user_id)?;
    println!("{:#?}", client.list_nodes(request).await?.into_inner());
    Ok(())
}

pub async fn delete_node(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = SchedulerClient::new(channel);
    let request = Request::new(DeleteNodeRequest { node_id });
    client.delete_node(request).await?;
    println!("deleted");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::swap_certs_secret_yaml;

    #[test]
    fn secret_yaml_keeps_every_pem_line_as_a_literal_block() {
        let pem = "-----BEGIN CERTIFICATE-----\nAAAA\nBBBB\n-----END CERTIFICATE-----\n";
        let yaml = swap_certs_secret_yaml("cln-swap-certs", "ember-nodes", &[("ca.pem", pem)]);
        assert_eq!(
            yaml,
            "apiVersion: v1\nkind: Secret\nmetadata:\n  name: cln-swap-certs\n  namespace: ember-nodes\n\
             type: Opaque\nstringData:\n  ca.pem: |\n    -----BEGIN CERTIFICATE-----\n    AAAA\n    BBBB\n    \
             -----END CERTIFICATE-----\n"
        );
    }
}
