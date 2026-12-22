//! Harness for ember's end-to-end tests.
//!
//! Talks to a live deployment brought up by `infra/up.sh` (`task e2e:up`),
//! which records where everything is in `.state/env`. User nodes are
//! registered and driven exactly the way the app does it - through
//! `ember-client`: mnemonic -> seed -> challenge-signed `Register`, then the
//! issued device identity over mTLS for every CLN proxy and Assets call.
//! Only the operator-side pieces go around ember: the swap provider node
//! (`cln-swap`, lightning-cli via kubectl), elementsd (mining, faucet), and
//! `ember-cli` (price pairs).

use anyhow::{anyhow, bail, Context, Result};
use ember_client::auth::AuthKey;
use ember_client::node::ClnClient;
use ember_client::pb::cln::{
    amount_or_any, amount_sat_or_all, listfunds_outputs::ListfundsOutputsStatus,
    listinvoices_invoices::ListinvoicesInvoicesStatus, Amount, AmountOrAny, AmountSat,
    AmountSatOrAll, ChannelState, ConnectRequest, FundchannelRequest, GetinfoRequest,
    InvoiceRequest, ListchannelsRequest, ListfundsRequest, ListinvoicesRequest,
    ListpeerchannelsChannels, ListpeerchannelsRequest, ListpeersRequest, NewaddrRequest,
    XpayRequest,
};
use ember_client::pb::ember::scheduler::v1::NodePhase;
use ember_client::{Assets, ClientTlsIdentity, EmberClient};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// assetswap-plugin's id for the native coin.
pub const LBTC: &str = "lbtc";

// ---------------------------------------------------------------------------
// Environment
// ---------------------------------------------------------------------------

/// Where the e2e deployment lives - read from `.state/env` (written by
/// `infra/up.sh`), each value overridable by the same-named env var.
#[derive(Clone, Debug)]
pub struct Env {
    pub namespace: String,
    pub addr: String,
    pub tls_dir: PathBuf,
    pub database_url: String,
    pub ember_cli: PathBuf,
    /// The issued test asset (64-hex Liquid asset id), "TKNB" in ListAssets.
    pub asset: String,
    /// cln-swap's node id.
    pub swap_node_id: String,
}

impl Env {
    pub fn load() -> Result<Self> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".state/env");
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "{} not found - start the infra with `task e2e:up`",
                path.display()
            )
        })?;
        let file: HashMap<&str, &str> = text
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .or_else(|| file.get(k).map(|v| v.to_string()))
                .ok_or_else(|| anyhow!("{k} missing from {}", path.display()))
        };
        Ok(Self {
            namespace: get("EMBER_E2E_NAMESPACE")?,
            addr: get("EMBER_E2E_ADDR")?,
            tls_dir: get("EMBER_E2E_TLS_DIR")?.into(),
            database_url: get("EMBER_E2E_DATABASE_URL")?,
            ember_cli: get("EMBER_E2E_EMBER_CLI")?.into(),
            asset: get("EMBER_E2E_ASSET")?,
            swap_node_id: get("EMBER_E2E_SWAP_NODE_ID")?,
        })
    }

    /// The deployment's pre-auth "app" identity (`ember-cli gen-app-cert`
    /// against this deployment's own CA) - what the app bakes in.
    pub fn app_identity(&self) -> Result<ClientTlsIdentity> {
        let read = |f: &str| {
            std::fs::read_to_string(self.tls_dir.join(f))
                .with_context(|| format!("reading {}", self.tls_dir.join(f).display()))
        };
        Ok(ClientTlsIdentity {
            cert_pem: read("app-cert.pem")?,
            key_pem: read("app-key.pem")?,
            ca_cert_pem: read("ca.pem")?,
        })
    }

    pub async fn app_client(&self) -> Result<EmberClient> {
        Ok(EmberClient::connect(self.addr.clone(), self.app_identity()?).await?)
    }

    /// The swap service's address as ember is configured to hand it out:
    /// its Service DNS name, not a pod IP.
    pub fn swap_service_addr(&self) -> String {
        format!("cln-swap.{}.svc.cluster.local:19735", self.namespace)
    }

    pub fn swap_node_id_bytes(&self) -> Vec<u8> {
        hex::decode(&self.swap_node_id).expect("swap node id is hex")
    }

    // --- operator-side tools --------------------------------------------------

    pub async fn kubectl(&self, args: &[&str]) -> Result<String> {
        let out = tokio::process::Command::new("kubectl")
            .arg("-n")
            .arg(&self.namespace)
            .args(args)
            .output()
            .await
            .context("running kubectl")?;
        if !out.status.success() {
            bail!(
                "kubectl {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8(out.stdout)?.trim().to_string())
    }

    /// lightning-cli on the swap provider node (cln-swap-0), parsed as JSON.
    pub async fn swap_cli(&self, args: &[&str]) -> Result<Value> {
        let mut full = vec![
            "exec",
            "cln-swap-0",
            "--",
            "lightning-cli",
            "--network=liquid-regtest",
        ];
        full.extend_from_slice(args);
        let out = self.kubectl(&full).await?;
        serde_json::from_str(&out).with_context(|| format!("lightning-cli {args:?}: {out}"))
    }

    pub async fn elements(&self, args: &[&str]) -> Result<String> {
        let mut full = vec![
            "exec",
            "elementsd-0",
            "--",
            "elements-cli",
            "-chain=liquid-regtest",
            "-rpcuser=ember",
            "-rpcpassword=embertest",
            "-rpcport=7041",
        ];
        full.extend_from_slice(args);
        self.kubectl(&full).await
    }

    pub async fn faucet(&self, args: &[&str]) -> Result<String> {
        let mut full = vec!["-rpcwallet=faucet"];
        full.extend_from_slice(args);
        self.elements(&full).await
    }

    pub async fn mine(&self, blocks: u32) -> Result<()> {
        let addr = self.faucet(&["getnewaddress"]).await?;
        let info: Value = serde_json::from_str(&self.faucet(&["getaddressinfo", &addr]).await?)?;
        let unconf = info["unconfidential"]
            .as_str()
            .ok_or_else(|| anyhow!("no unconfidential address"))?;
        self.elements(&["generatetoaddress", &blocks.to_string(), unconf])
            .await?;
        Ok(())
    }

    /// Sends `sat` L-BTC from the faucet wallet to `address`.
    pub async fn send_lbtc(&self, address: &str, sat: u64) -> Result<String> {
        let btc = format!("{}.{:08}", sat / 100_000_000, sat % 100_000_000);
        self.faucet(&["sendtoaddress", address, &btc]).await
    }

    pub async fn ember_cli(&self, args: &[&str]) -> Result<String> {
        let out = tokio::process::Command::new(&self.ember_cli)
            .args(args)
            .arg("--database-url")
            .arg(&self.database_url)
            .output()
            .await
            .context("running ember-cli")?;
        if !out.status.success() {
            bail!(
                "ember-cli {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    pub async fn set_price_pair(&self, rate_ppm: u64, fee_base_msat: u64) -> Result<()> {
        self.ember_cli(&[
            "set-price-pair",
            "--from-asset",
            LBTC,
            "--to-asset",
            &self.asset,
            "--rate-ppm",
            &rate_ppm.to_string(),
            "--fee-base-msat",
            &fee_base_msat.to_string(),
        ])
        .await?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Polling
// ---------------------------------------------------------------------------

/// Polls `f` every 2s until it yields `Some`, failing after `timeout` with
/// the last error seen (errors count as "not yet", not as failure - nodes
/// and gossip are eventually consistent).
pub async fn eventually<T, F, Fut>(what: &str, timeout: Duration, mut f: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Option<T>>>,
{
    let start = Instant::now();
    let mut last_err = None;
    loop {
        match f().await {
            Ok(Some(v)) => return Ok(v),
            Ok(None) => {}
            Err(e) => last_err = Some(e),
        }
        if start.elapsed() > timeout {
            let detail = last_err
                .map(|e| format!(" (last error: {e:#})"))
                .unwrap_or_default();
            bail!("timed out after {timeout:?} waiting for {what}{detail}");
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

pub fn step(msg: &str) {
    println!("\n=== {msg}");
}

// ---------------------------------------------------------------------------
// A user, as the app sees them
// ---------------------------------------------------------------------------

pub struct User {
    pub name: String,
    /// ember's own node id (a UUID - also names the node's k8s resources).
    pub node_uuid: String,
    /// The CLN node's public key.
    pub pubkey: Vec<u8>,
    client: EmberClient,
}

impl User {
    /// Registers a brand-new user the way the app's onboarding does, then
    /// waits until ember reports the node Running and CLN answers getinfo
    /// through the proxy.
    pub async fn register(env: &Env, name: &str) -> Result<Self> {
        let app_identity = env.app_identity()?;
        let app = env.app_client().await?;
        let mnemonic = bip39::Mnemonic::generate_in(bip39::Language::English, 24)?;
        let seed = mnemonic.to_seed("");
        let auth_key = AuthKey::from_seed(&seed)?;
        let registered = app
            .scheduler()
            .register(
                &auth_key,
                "liquid-regtest",
                mnemonic.to_string(),
                "",
                app_identity.ca_cert_pem.clone(),
            )
            .await
            .with_context(|| format!("registering {name}"))?;
        let client = EmberClient::connect(env.addr.clone(), registered.device_identity).await?;

        let scheduler = client.scheduler();
        eventually(
            &format!("{name}'s node to be Running"),
            Duration::from_secs(240),
            || {
                let scheduler = scheduler.clone();
                async move {
                    let info = scheduler.node_info().await?;
                    Ok(info
                        .node
                        .filter(|n| n.phase == NodePhase::Running as i32)
                        .map(|_| ()))
                }
            },
        )
        .await?;

        let info = eventually(
            &format!("{name}'s CLN getinfo"),
            Duration::from_secs(120),
            || {
                let mut node = client.node_client();
                async move { Ok(Some(node.getinfo(GetinfoRequest {}).await?.into_inner())) }
            },
        )
        .await?;
        println!(
            "{name}: ember node {} / CLN {}",
            registered.node_id,
            hex::encode(&info.id)
        );
        Ok(Self {
            name: name.to_string(),
            node_uuid: registered.node_id,
            pubkey: info.id,
            client,
        })
    }

    pub fn node(&self) -> ClnClient {
        self.client.node_client()
    }

    pub fn assets(&self) -> Assets {
        self.client.assets()
    }

    pub fn pubkey_hex(&self) -> String {
        hex::encode(&self.pubkey)
    }

    pub async fn pod_ip(&self, env: &Env) -> Result<String> {
        env.kubectl(&[
            "get",
            "pod",
            &format!("cln-{}-0", self.node_uuid),
            "-o",
            "jsonpath={.status.podIP}",
        ])
        .await
    }

    pub async fn is_connected_to(&self, peer: &[u8]) -> Result<bool> {
        let peers = self
            .node()
            .list_peers(ListpeersRequest {
                id: Some(peer.to_vec()),
                ..Default::default()
            })
            .await?
            .into_inner()
            .peers;
        Ok(peers.iter().any(|p| p.connected))
    }

    pub async fn connect(&self, peer: &User, env: &Env) -> Result<()> {
        let host = peer.pod_ip(env).await?;
        self.node()
            .connect_peer(ConnectRequest {
                id: peer.pubkey_hex(),
                host: Some(host),
                port: Some(19735), // CLN_P2P_PORT (scheduler::P2P_PORT)
            })
            .await
            .with_context(|| format!("{} connecting to {}", self.name, peer.name))?;
        Ok(())
    }

    /// Funds this node's on-chain wallet from the faucet and waits for it
    /// to confirm.
    pub async fn fund_onchain(&self, env: &Env, sat: u64) -> Result<()> {
        let addr = self
            .node()
            .new_addr(NewaddrRequest::default())
            .await?
            .into_inner()
            .bech32
            .ok_or_else(|| anyhow!("newaddr returned no address"))?;
        env.send_lbtc(&addr, sat).await?;
        Ok(())
    }

    pub async fn confirmed_onchain_sat(&self) -> Result<u64> {
        let outputs = self
            .node()
            .list_funds(ListfundsRequest::default())
            .await?
            .into_inner()
            .outputs;
        Ok(outputs
            .iter()
            .filter(|o| o.status == ListfundsOutputsStatus::Confirmed as i32)
            .map(|o| o.amount_msat.as_ref().map_or(0, |a| a.msat) / 1000)
            .sum())
    }

    pub async fn fund_channel(&self, peer: &[u8], sat: u64, push_msat: u64) -> Result<()> {
        self.node()
            .fund_channel(FundchannelRequest {
                id: peer.to_vec(),
                amount: Some(AmountSatOrAll {
                    value: Some(amount_sat_or_all::Value::AmountSat(AmountSat { sat })),
                }),
                push_msat: (push_msat > 0).then_some(Amount { msat: push_msat }),
                announce: Some(true),
                ..Default::default()
            })
            .await
            .with_context(|| format!("{} fundchannel", self.name))?;
        Ok(())
    }

    pub async fn channels(&self) -> Result<Vec<ListpeerchannelsChannels>> {
        Ok(self
            .node()
            .list_peer_channels(ListpeerchannelsRequest::default())
            .await?
            .into_inner()
            .channels)
    }

    /// True once this node has `count` channels and all are CHANNELD_NORMAL.
    pub async fn channels_normal(&self, count: usize) -> Result<bool> {
        let chans = self.channels().await?;
        Ok(chans.len() >= count
            && chans
                .iter()
                .all(|c| c.state == ChannelState::ChanneldNormal as i32))
    }

    /// The short channel id of this node's plain L-BTC channel to `peer`.
    pub async fn lbtc_scid_to(&self, peer: &[u8]) -> Result<String> {
        self.channels()
            .await?
            .into_iter()
            .find(|c| c.peer_id == peer && c.asset.is_none())
            .and_then(|c| c.short_channel_id)
            .ok_or_else(|| anyhow!("{} has no L-BTC channel to that peer", self.name))
    }

    pub async fn knows_channel(&self, scid: &str) -> Result<bool> {
        let chans = self
            .node()
            .list_channels(ListchannelsRequest {
                short_channel_id: Some(scid.to_string()),
                ..Default::default()
            })
            .await?
            .into_inner()
            .channels;
        Ok(!chans.is_empty())
    }

    pub async fn invoice(&self, label: &str, msat: u64) -> Result<String> {
        Ok(self
            .node()
            .invoice(InvoiceRequest {
                label: label.to_string(),
                description: label.to_string(),
                amount_msat: Some(AmountOrAny {
                    value: Some(amount_or_any::Value::Amount(Amount { msat })),
                }),
                ..Default::default()
            })
            .await?
            .into_inner()
            .bolt11)
    }

    pub async fn xpay(&self, bolt11: &str) -> Result<()> {
        self.node()
            .xpay(XpayRequest {
                invstring: bolt11.to_string(),
                ..Default::default()
            })
            .await
            .with_context(|| format!("{} xpay", self.name))?;
        Ok(())
    }

    /// (paid?, amount received msat, preimage hex) of this node's invoice `label`.
    pub async fn invoice_state(&self, label: &str) -> Result<(bool, u64, String)> {
        let inv = self
            .node()
            .list_invoices(ListinvoicesRequest {
                label: Some(label.to_string()),
                ..Default::default()
            })
            .await?
            .into_inner()
            .invoices
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("{} has no invoice {label}", self.name))?;
        Ok((
            inv.status == ListinvoicesInvoicesStatus::Paid as i32,
            inv.amount_received_msat.map_or(0, |a| a.msat),
            inv.payment_preimage.map(hex::encode).unwrap_or_default(),
        ))
    }

    /// This node's channel balance in `asset` ("lbtc" for L-BTC), via
    /// ember's Assets API - the number the app's balance cards show.
    pub async fn asset_balance_msat(&self, asset: &str) -> Result<u64> {
        Ok(self
            .assets()
            .balances()
            .await?
            .into_iter()
            .find(|b| b.asset == asset)
            .map_or(0, |b| b.channel_balance_msat))
    }
}
