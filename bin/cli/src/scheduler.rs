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
    rate_ppm: u32,
    fee_base_msat: u32,
) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    if rate_ppm == 0 {
        return Err("--rate-ppm must be greater than 0".into());
    }
    let pair = domain::registry::PricePair {
        from_asset: from_asset.to_string(),
        to_asset: to_asset.to_string(),
        rate_ppm: rate_ppm.into(),
        fee_base_msat: fee_base_msat.into(),
    };
    registry.set_price_pair(&pair).await?;
    println!("price pair set: {from_asset} -> {to_asset} at {rate_ppm} ppm + {fee_base_msat} msat");
    Ok(())
}

pub async fn delete_price_pair(database_url: &str, to_asset: &str) -> Result<(), CliError> {
    let registry = domain::registry::Registry::connect(database_url).await?;
    registry.migrate().await?;
    if registry.delete_price_pair(to_asset).await? {
        println!("price pair for {to_asset} deleted");
    } else {
        println!("no price pair for {to_asset}");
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
