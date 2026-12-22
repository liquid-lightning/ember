// ember.explorer.v1.Explorer (proto/ember/explorer.proto): read-only,
// public data about the network for public-facing services such as poker.
// Served only on the cluster-internal gRPC listener (`main.rs`,
// INTERNAL_GRPC_ADDR), never the public mTLS one, so it checks no caller
// identity: everything it returns is public anyway (gossip, or ember's own
// public configuration).
//
// Network data comes from the swap-service node (the infra repo's cln-swap manifest) over
// its cln-grpc, with ember's shared client identity (`ChannelCache`). It is
// the one node that always runs, takes part in gossip, and holds every
// swap's record. Both data sources sit behind traits (`SwapNode`,
// `PublicSettings`), so the mapping below is tested without a node or a
// database.
use std::collections::BTreeMap;
use std::sync::Arc;

use domain::registry::{PricePair, Registry};
use proto::cln::listhtlcs_htlcs::ListhtlcsHtlcsDirection;
use proto::cln::listhtlcs_request::ListhtlcsIndex;
use proto::cln::listsendpays_payments::ListsendpaysPaymentsStatus;
use proto::cln::node_client::NodeClient;
use proto::cln::{
    DecodeRequest, DecodeResponse, GetinfoRequest, GetinfoResponse, ListchannelsChannels,
    ListchannelsRequest, ListdatastoreRequest, ListhtlcsHtlcs, ListhtlcsRequest, ListnodesNodes,
    ListnodesRequest, ListsendpaysPayments, ListsendpaysRequest,
};
use proto::ember::explorer::v1::explorer_server::Explorer;
use proto::ember::explorer::v1::swap_leg::Status as LegStatus;
use proto::ember::explorer::v1::swap_trace::State as SwapState;
use proto::ember::explorer::v1::{
    Asset, AssetPrice, ChannelPolicy, GetGraphRequest, GetNetworkStatusRequest,
    GetSwapTraceRequest, Graph, GraphChannel, GraphNode, ListAssetsRequest, ListAssetsResponse,
    ListSwapProvidersRequest, ListSwapProvidersResponse, NetworkStatus, SwapLeg, SwapPair,
    SwapProvider, SwapTrace,
};
use serde::Deserialize;
use tonic::transport::Channel;
use tonic::{Request, Response, Status};

use crate::assets_service::reference_pair;
use crate::channel_cache::ChannelCache;
use crate::config::SupportedAsset;

/// What gossip calls every announced channel's asset: asset channels are
/// never announced, so all of them are ordinary L-BTC channels.
const GOSSIP_ASSET: &str = "lbtc";

/// `listhtlcs` can't filter by payment hash, so a trace pages through the
/// swap node's HTLCs: this many per call, at most `HTLC_SCAN_PAGES` calls.
const HTLC_PAGE: u32 = 1000;
const HTLC_SCAN_PAGES: u64 = 100;

/// The swap node, as far as the explorer needs it. `ClnSwapNode` is the
/// real one; tests use a fake.
#[tonic::async_trait]
pub trait SwapNode: Send + Sync + 'static {
    async fn getinfo(&self) -> Result<GetinfoResponse, Status>;
    async fn list_nodes(&self) -> Result<Vec<ListnodesNodes>, Status>;
    async fn list_channels(&self) -> Result<Vec<ListchannelsChannels>, Status>;
    /// The assetswap-plugin quote record for `payment_hash` (its datastore
    /// entry, JSON), if there is one.
    async fn swap_record(&self, payment_hash: &str) -> Result<Option<String>, Status>;
    async fn decode(&self, invoice: &str) -> Result<DecodeResponse, Status>;
    /// The incoming HTLC with `payment_hash`, if the node still has it.
    async fn incoming_htlc(&self, payment_hash: &[u8]) -> Result<Option<ListhtlcsHtlcs>, Status>;
    async fn send_pays(&self, payment_hash: &[u8]) -> Result<Vec<ListsendpaysPayments>, Status>;
}

/// ember's own public configuration, as far as the explorer needs it.
#[tonic::async_trait]
pub trait PublicSettings: Send + Sync + 'static {
    async fn price_pairs(&self) -> Result<Vec<PricePair>, Status>;
    /// The swap-service node id (`ember-cli set-swap-service`), if set.
    async fn swap_service_node_id(&self) -> Result<Option<String>, Status>;
}

#[tonic::async_trait]
impl PublicSettings for Registry {
    async fn price_pairs(&self) -> Result<Vec<PricePair>, Status> {
        self.list_price_pairs().await.map_err(|e| {
            tracing::error!(error = %e, "listing price pairs");
            Status::internal("listing price pairs failed")
        })
    }

    async fn swap_service_node_id(&self) -> Result<Option<String>, Status> {
        self.swap_service()
            .await
            .map(|s| s.map(|(node_id, _)| node_id))
            .map_err(|e| {
                tracing::error!(error = %e, "reading swap service");
                Status::internal("reading swap service failed")
            })
    }
}

/// The swap node over cln-grpc. `grpc_addr` is `SWAP_NODE_GRPC_ADDR`
/// (host:port); `None` = not configured, and every call says so.
pub struct ClnSwapNode {
    channels: Arc<ChannelCache>,
    grpc_addr: Option<String>,
}

impl ClnSwapNode {
    pub fn new(channels: Arc<ChannelCache>, grpc_addr: Option<String>) -> Self {
        Self {
            channels,
            grpc_addr,
        }
    }

    async fn client(&self) -> Result<NodeClient<Channel>, Status> {
        let addr = self.grpc_addr.as_deref().ok_or_else(|| {
            Status::failed_precondition("swap node not configured (SWAP_NODE_GRPC_ADDR)")
        })?;
        let channel = self.channels.get_or_connect(addr).await?;
        Ok(NodeClient::new(channel))
    }
}

/// A failed call to the swap node: the caller can't fix it, and the
/// node's own message may say more than a public client should see.
fn unavailable(method: &str, status: Status) -> Status {
    tracing::warn!(method, error = %status, "swap node call failed");
    Status::unavailable(format!("swap node: {method} failed"))
}

#[tonic::async_trait]
impl SwapNode for ClnSwapNode {
    async fn getinfo(&self) -> Result<GetinfoResponse, Status> {
        let mut client = self.client().await?;
        client
            .getinfo(GetinfoRequest {})
            .await
            .map(Response::into_inner)
            .map_err(|e| unavailable("getinfo", e))
    }

    async fn list_nodes(&self) -> Result<Vec<ListnodesNodes>, Status> {
        let mut client = self.client().await?;
        client
            .list_nodes(ListnodesRequest { id: None })
            .await
            .map(|r| r.into_inner().nodes)
            .map_err(|e| unavailable("listnodes", e))
    }

    async fn list_channels(&self) -> Result<Vec<ListchannelsChannels>, Status> {
        let mut client = self.client().await?;
        client
            .list_channels(ListchannelsRequest::default())
            .await
            .map(|r| r.into_inner().channels)
            .map_err(|e| unavailable("listchannels", e))
    }

    async fn swap_record(&self, payment_hash: &str) -> Result<Option<String>, Status> {
        let mut client = self.client().await?;
        let key = swap_record_key(payment_hash);
        let entries = client
            .list_datastore(ListdatastoreRequest { key: key.clone() })
            .await
            .map_err(|e| unavailable("listdatastore", e))?
            .into_inner()
            .datastore;
        Ok(entries
            .into_iter()
            .find(|e| e.key == key)
            .and_then(|e| e.string))
    }

    async fn decode(&self, invoice: &str) -> Result<DecodeResponse, Status> {
        let mut client = self.client().await?;
        client
            .decode(DecodeRequest {
                string: invoice.to_string(),
            })
            .await
            .map(Response::into_inner)
            .map_err(|e| unavailable("decode", e))
    }

    async fn incoming_htlc(&self, payment_hash: &[u8]) -> Result<Option<ListhtlcsHtlcs>, Status> {
        let mut client = self.client().await?;
        let mut start = 0;
        for _ in 0..HTLC_SCAN_PAGES {
            let htlcs = client
                .list_htlcs(ListhtlcsRequest {
                    id: None,
                    index: Some(ListhtlcsIndex::Created as i32),
                    start: Some(start),
                    limit: Some(HTLC_PAGE),
                })
                .await
                .map_err(|e| unavailable("listhtlcs", e))?
                .into_inner()
                .htlcs;
            if let Some(found) = htlcs.iter().find(|h| {
                h.payment_hash == payment_hash && h.direction == ListhtlcsHtlcsDirection::In as i32
            }) {
                return Ok(Some(found.clone()));
            }
            match htlcs.iter().filter_map(|h| h.created_index).max() {
                Some(last) if htlcs.len() == HTLC_PAGE as usize => start = last + 1,
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    async fn send_pays(&self, payment_hash: &[u8]) -> Result<Vec<ListsendpaysPayments>, Status> {
        let mut client = self.client().await?;
        client
            .list_send_pays(ListsendpaysRequest {
                payment_hash: Some(payment_hash.to_vec()),
                ..Default::default()
            })
            .await
            .map(|r| r.into_inner().payments)
            .map_err(|e| unavailable("listsendpays", e))
    }
}

/// assetswap-plugin's datastore key for a swap (its `protocol::quote_key`).
fn swap_record_key(payment_hash: &str) -> Vec<String> {
    vec![
        "assetswap".to_string(),
        "quote".to_string(),
        payment_hash.to_string(),
    ]
}

pub struct ExplorerService<N, S> {
    node: N,
    settings: S,
    assets: Vec<SupportedAsset>,
}

impl<N: SwapNode, S: PublicSettings> ExplorerService<N, S> {
    pub fn new(node: N, settings: S, assets: Vec<SupportedAsset>) -> Self {
        Self {
            node,
            settings,
            assets,
        }
    }
}

#[tonic::async_trait]
impl<N: SwapNode, S: PublicSettings> Explorer for ExplorerService<N, S> {
    async fn get_network_status(
        &self,
        _request: Request<GetNetworkStatusRequest>,
    ) -> Result<Response<NetworkStatus>, Status> {
        let info = self.node.getinfo().await?;
        Ok(Response::new(network_status(info)))
    }

    async fn get_graph(
        &self,
        _request: Request<GetGraphRequest>,
    ) -> Result<Response<Graph>, Status> {
        let nodes = self.node.list_nodes().await?;
        let channels = self.node.list_channels().await?;
        Ok(Response::new(build_graph(nodes, channels)))
    }

    async fn list_assets(
        &self,
        _request: Request<ListAssetsRequest>,
    ) -> Result<Response<ListAssetsResponse>, Status> {
        let pairs = self.settings.price_pairs().await?;
        Ok(Response::new(ListAssetsResponse {
            assets: assets_with_prices(&self.assets, &pairs),
        }))
    }

    async fn list_swap_providers(
        &self,
        _request: Request<ListSwapProvidersRequest>,
    ) -> Result<Response<ListSwapProvidersResponse>, Status> {
        let Some(node_id) = self.settings.swap_service_node_id().await? else {
            return Ok(Response::new(ListSwapProvidersResponse::default()));
        };
        let pairs = self.settings.price_pairs().await?;
        // Best-effort: the alias is decoration, the provider is listed
        // even while its node can't be reached.
        let alias = match self.node.getinfo().await {
            Ok(info) if hex::encode(&info.id) == node_id && !info.alias.is_empty() => {
                Some(info.alias)
            }
            _ => None,
        };
        Ok(Response::new(ListSwapProvidersResponse {
            providers: vec![SwapProvider {
                node_id,
                alias,
                pairs: pairs.iter().map(swap_pair).collect(),
            }],
        }))
    }

    async fn get_swap_trace(
        &self,
        request: Request<GetSwapTraceRequest>,
    ) -> Result<Response<SwapTrace>, Status> {
        let payment_hash = parse_payment_hash(&request.into_inner().payment_hash)?;
        let hash_hex = hex::encode(&payment_hash);
        let record = self
            .node
            .swap_record(&hash_hex)
            .await?
            .ok_or_else(|| Status::not_found("no swap with this payment hash"))?;
        let record: SwapRecord = serde_json::from_str(&record).map_err(|e| {
            tracing::warn!(payment_hash = %hash_hex, error = %e, "unreadable swap record");
            Status::internal("unreadable swap record")
        })?;

        let provider = self.node.getinfo().await?;
        let provider_id = hex::encode(&provider.id);
        let invoice = match self.node.decode(&record.final_bolt11).await {
            Ok(d) if d.valid => Some(d),
            Ok(_) => None,
            Err(e) => return Err(e),
        };
        let leg1_htlc = self.node.incoming_htlc(&payment_hash).await?;
        // Leg 2 is paid by the provider itself unless the record says
        // another node (`assetswap-remote`) paid it: then only that node
        // has its payment parts.
        let leg2_parts = match record.leg2_node.as_deref() {
            Some(other) if other != provider_id => Vec::new(),
            _ => self.node.send_pays(&payment_hash).await?,
        };

        Ok(Response::new(build_trace(
            hash_hex,
            provider_id,
            &record,
            invoice.as_ref(),
            leg1_htlc.as_ref(),
            &leg2_parts,
        )))
    }
}

/// assetswap-plugin's quote record (its `protocol::QuoteRecord`): only the
/// fields a public trace uses. The preimage it also holds is never read.
#[derive(Deserialize, Debug)]
struct SwapRecord {
    state: String,
    from_asset: String,
    to_asset: String,
    final_bolt11: String,
    #[serde(default)]
    leg2_node: Option<String>,
    #[serde(default)]
    paying_since: Option<u64>,
}

fn parse_payment_hash(s: &str) -> Result<Vec<u8>, Status> {
    let s = s.trim();
    if s.len() != 64 {
        return Err(Status::invalid_argument(
            "payment_hash must be 64 hex characters",
        ));
    }
    hex::decode(s).map_err(|_| Status::invalid_argument("payment_hash must be hex"))
}

fn network_status(info: GetinfoResponse) -> NetworkStatus {
    let warnings: Vec<String> = [info.warning_bitcoind_sync, info.warning_lightningd_sync]
        .into_iter()
        .flatten()
        .collect();
    NetworkStatus {
        network: info.network,
        blockheight: info.blockheight,
        synced: warnings.is_empty(),
        warnings,
        observer_node_id: hex::encode(info.id),
    }
}

/// Gossip's nodes and channels as one graph: public channels only, both
/// directions of a channel merged into one entry, and every node a channel
/// touches listed even before its own announcement arrives.
fn build_graph(nodes: Vec<ListnodesNodes>, channels: Vec<ListchannelsChannels>) -> Graph {
    let mut merged: BTreeMap<String, GraphChannel> = BTreeMap::new();
    for c in channels.into_iter().filter(|c| c.public) {
        let (source, destination) = (hex::encode(&c.source), hex::encode(&c.destination));
        let (node1, node2) = if source <= destination {
            (source.clone(), destination)
        } else {
            (destination, source.clone())
        };
        let entry = merged
            .entry(c.short_channel_id.clone())
            .or_insert_with(|| GraphChannel {
                short_channel_id: c.short_channel_id.clone(),
                node1,
                node2,
                capacity_msat: c.amount_msat.as_ref().map_or(0, |a| a.msat),
                asset: GOSSIP_ASSET.to_string(),
                policies: Vec::new(),
            });
        entry.policies.push(ChannelPolicy {
            source,
            active: c.active,
            base_fee_msat: c.base_fee_millisatoshi,
            fee_ppm: c.fee_per_millionth,
            cltv_delta: c.delay,
            htlc_minimum_msat: c.htlc_minimum_msat.as_ref().map_or(0, |a| a.msat),
            htlc_maximum_msat: c.htlc_maximum_msat.as_ref().map_or(0, |a| a.msat),
            last_update: c.last_update,
        });
    }
    for c in merged.values_mut() {
        c.policies.sort_by(|a, b| a.source.cmp(&b.source));
    }

    let mut graph_nodes: BTreeMap<String, GraphNode> = nodes
        .into_iter()
        .map(|n| {
            let node_id = hex::encode(&n.nodeid);
            let node = GraphNode {
                node_id: node_id.clone(),
                alias: n.alias.filter(|a| !a.is_empty()),
                color: n.color.map(hex::encode),
                last_timestamp: n.last_timestamp,
            };
            (node_id, node)
        })
        .collect();
    for c in merged.values() {
        for id in [&c.node1, &c.node2] {
            graph_nodes.entry(id.clone()).or_insert_with(|| GraphNode {
                node_id: id.clone(),
                ..Default::default()
            });
        }
    }

    Graph {
        nodes: graph_nodes.into_values().collect(),
        channels: merged.into_values().collect(),
    }
}

/// Every supported asset with its reference price, picked the same way
/// ember's own `Assets::ListAssets` does.
fn assets_with_prices(assets: &[SupportedAsset], pairs: &[PricePair]) -> Vec<Asset> {
    assets
        .iter()
        .map(|a| Asset {
            id: a.id.clone(),
            symbol: a.symbol.clone(),
            name: a.name.clone(),
            precision: a.precision,
            price: reference_pair(pairs, &a.id).map(|p| AssetPrice {
                from_asset: p.from_asset.clone(),
                rate_ppm: p.rate_ppm.max(0) as u64,
                fee_base_msat: p.fee_base_msat.max(0) as u64,
            }),
        })
        .collect()
}

fn swap_pair(p: &PricePair) -> SwapPair {
    SwapPair {
        from_asset: p.from_asset.clone(),
        to_asset: p.to_asset.clone(),
        rate_ppm: p.rate_ppm.max(0) as u64,
        fee_base_msat: p.fee_base_msat.max(0) as u64,
    }
}

fn swap_state(state: &str) -> SwapState {
    match state {
        "claimed" => SwapState::Claimed,
        "paying" => SwapState::Paying,
        "complete" => SwapState::Complete,
        "failed" => SwapState::Failed,
        _ => SwapState::Unspecified,
    }
}

/// Builds the public trace of one swap. Deliberately leaves out what only
/// the payer and payee should know: the invoice itself (payee, description),
/// the preimage, and which channels the provider used.
fn build_trace(
    payment_hash: String,
    provider_node_id: String,
    record: &SwapRecord,
    invoice: Option<&DecodeResponse>,
    leg1_htlc: Option<&ListhtlcsHtlcs>,
    leg2_parts: &[ListsendpaysPayments],
) -> SwapTrace {
    let state = swap_state(&record.state);
    // Both legs end together: leg 1 is settled only once leg 2 is paid,
    // and failed back only once leg 2 failed.
    let leg_status = match state {
        SwapState::Complete => LegStatus::Complete,
        SwapState::Failed => LegStatus::Failed,
        SwapState::Claimed | SwapState::Paying => LegStatus::Pending,
        SwapState::Unspecified => LegStatus::Unspecified,
    };

    let leg2_amount = invoice.and_then(|d| d.amount_msat.as_ref()).map(|a| a.msat);
    let complete: Vec<&ListsendpaysPayments> = leg2_parts
        .iter()
        .filter(|p| p.status == ListsendpaysPaymentsStatus::Complete as i32)
        .collect();
    let leg2_fee = match (leg2_amount, complete.is_empty()) {
        (Some(amount), false) => {
            let sent: u64 = complete
                .iter()
                .map(|p| p.amount_sent_msat.as_ref().map_or(0, |a| a.msat))
                .sum();
            Some(sent.saturating_sub(amount))
        }
        _ => None,
    };

    SwapTrace {
        payment_hash,
        state: state as i32,
        provider_node_id,
        leg1: Some(SwapLeg {
            asset: record.from_asset.clone(),
            amount_msat: leg1_htlc
                .and_then(|h| h.amount_msat.as_ref())
                .map(|a| a.msat),
            fee_msat: None,
            cltv: leg1_htlc.map(|h| h.expiry),
            status: leg_status as i32,
            completed_at: None,
        }),
        leg2: Some(SwapLeg {
            asset: record.to_asset.clone(),
            amount_msat: leg2_amount,
            fee_msat: leg2_fee,
            cltv: invoice.and_then(|d| d.min_final_cltv_expiry),
            status: leg_status as i32,
            completed_at: complete.iter().filter_map(|p| p.completed_at).max(),
        }),
        started_at: record.paying_since,
    }
}

/// Counts, for logs and tests: how many channels of each asset a graph has.
#[cfg(test)]
fn channels_by_asset(graph: &Graph) -> std::collections::HashMap<String, usize> {
    let mut counts = std::collections::HashMap::new();
    for c in &graph.channels {
        *counts.entry(c.asset.clone()).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::cln::Amount;
    use std::sync::Mutex;

    const A: [u8; 33] = [2; 33];
    const B: [u8; 33] = [3; 33];
    const HASH: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    fn msat(v: u64) -> Option<Amount> {
        Some(Amount { msat: v })
    }

    fn half(
        scid: &str,
        source: [u8; 33],
        destination: [u8; 33],
        public: bool,
    ) -> ListchannelsChannels {
        ListchannelsChannels {
            source: source.to_vec(),
            destination: destination.to_vec(),
            short_channel_id: scid.to_string(),
            public,
            amount_msat: msat(1_000_000),
            active: true,
            base_fee_millisatoshi: 1000,
            fee_per_millionth: 10,
            delay: 18,
            htlc_minimum_msat: msat(1),
            htlc_maximum_msat: msat(990_000),
            last_update: 1_700_000_000,
            ..Default::default()
        }
    }

    #[derive(Default)]
    struct FakeNode {
        info: GetinfoResponse,
        nodes: Vec<ListnodesNodes>,
        channels: Vec<ListchannelsChannels>,
        record: Option<String>,
        invoice: Option<DecodeResponse>,
        htlc: Option<ListhtlcsHtlcs>,
        parts: Vec<ListsendpaysPayments>,
        send_pays_calls: Mutex<u32>,
    }

    #[tonic::async_trait]
    impl SwapNode for FakeNode {
        async fn getinfo(&self) -> Result<GetinfoResponse, Status> {
            Ok(self.info.clone())
        }
        async fn list_nodes(&self) -> Result<Vec<ListnodesNodes>, Status> {
            Ok(self.nodes.clone())
        }
        async fn list_channels(&self) -> Result<Vec<ListchannelsChannels>, Status> {
            Ok(self.channels.clone())
        }
        async fn swap_record(&self, payment_hash: &str) -> Result<Option<String>, Status> {
            assert_eq!(payment_hash, HASH);
            Ok(self.record.clone())
        }
        async fn decode(&self, _invoice: &str) -> Result<DecodeResponse, Status> {
            self.invoice
                .clone()
                .ok_or_else(|| Status::invalid_argument("bad invoice"))
        }
        async fn incoming_htlc(&self, _hash: &[u8]) -> Result<Option<ListhtlcsHtlcs>, Status> {
            Ok(self.htlc.clone())
        }
        async fn send_pays(&self, _hash: &[u8]) -> Result<Vec<ListsendpaysPayments>, Status> {
            *self.send_pays_calls.lock().unwrap() += 1;
            Ok(self.parts.clone())
        }
    }

    struct FakeSettings {
        pairs: Vec<PricePair>,
        swap_node: Option<String>,
    }

    #[tonic::async_trait]
    impl PublicSettings for FakeSettings {
        async fn price_pairs(&self) -> Result<Vec<PricePair>, Status> {
            Ok(self.pairs.clone())
        }
        async fn swap_service_node_id(&self) -> Result<Option<String>, Status> {
            Ok(self.swap_node.clone())
        }
    }

    fn pair(from: &str, to: &str, rate: i64) -> PricePair {
        PricePair {
            from_asset: from.to_string(),
            to_asset: to.to_string(),
            rate_ppm: rate,
            fee_base_msat: 500,
        }
    }

    fn service(node: FakeNode, swap_node: Option<&str>) -> ExplorerService<FakeNode, FakeSettings> {
        ExplorerService::new(
            node,
            FakeSettings {
                pairs: vec![
                    pair("lbtc", "usdt", 1_000),
                    pair("usdt", "lbtc", 1_000_000_000),
                ],
                swap_node: swap_node.map(str::to_string),
            },
            vec![
                SupportedAsset {
                    id: "lbtc".to_string(),
                    symbol: "L-BTC".to_string(),
                    name: "Liquid Bitcoin".to_string(),
                    precision: 8,
                },
                SupportedAsset {
                    id: "usdt".to_string(),
                    symbol: "USDt".to_string(),
                    name: "Tether USD".to_string(),
                    precision: 8,
                },
            ],
        )
    }

    fn provider_info() -> GetinfoResponse {
        GetinfoResponse {
            id: A.to_vec(),
            alias: "swap".to_string(),
            network: "liquid-testnet".to_string(),
            blockheight: 1234,
            ..Default::default()
        }
    }

    fn record(state: &str, leg2_node: Option<&str>) -> String {
        let mut r = serde_json::json!({
            "state": state,
            "from_asset": "lbtc",
            "to_asset": "usdt",
            "final_bolt11": "lntb1...",
            "v": 2,
            "paying_since": 1_700_000_100u64,
            "preimage": "ff".repeat(32),
        });
        if let Some(n) = leg2_node {
            r["leg2_node"] = serde_json::Value::String(n.to_string());
        }
        r.to_string()
    }

    fn invoice(amount: u64) -> DecodeResponse {
        DecodeResponse {
            valid: true,
            amount_msat: msat(amount),
            min_final_cltv_expiry: Some(18),
            ..Default::default()
        }
    }

    fn part(
        sent: u64,
        status: ListsendpaysPaymentsStatus,
        completed_at: u64,
    ) -> ListsendpaysPayments {
        ListsendpaysPayments {
            status: status as i32,
            amount_sent_msat: msat(sent),
            completed_at: Some(completed_at),
            payment_preimage: Some(vec![0xff; 32]),
            ..Default::default()
        }
    }

    #[test]
    fn graph_merges_both_directions_and_drops_private_channels() {
        let graph = build_graph(
            vec![ListnodesNodes {
                nodeid: A.to_vec(),
                alias: Some("alice".to_string()),
                color: Some(vec![0xff, 0, 0]),
                ..Default::default()
            }],
            vec![
                half("1x1x0", B, A, true),
                half("1x1x0", A, B, true),
                half("2x1x0", A, B, false),
            ],
        );
        assert_eq!(
            graph.channels.len(),
            1,
            "private channel must not be listed"
        );
        let c = &graph.channels[0];
        assert_eq!(c.node1, hex::encode(A));
        assert_eq!(c.node2, hex::encode(B));
        assert_eq!(c.capacity_msat, 1_000_000);
        assert_eq!(c.asset, "lbtc");
        assert_eq!(c.policies.len(), 2);
        assert_eq!(c.policies[0].source, hex::encode(A));

        // B has no announcement yet but is still a node of the graph.
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.nodes[0].alias.as_deref(), Some("alice"));
        assert_eq!(graph.nodes[0].color.as_deref(), Some("ff0000"));
        assert_eq!(graph.nodes[1].node_id, hex::encode(B));
        assert_eq!(graph.nodes[1].alias, None);
        assert_eq!(channels_by_asset(&graph).get("lbtc"), Some(&1));
    }

    #[test]
    fn network_status_is_synced_only_without_warnings() {
        let synced = network_status(provider_info());
        assert!(synced.synced);
        assert_eq!(synced.blockheight, 1234);
        assert_eq!(synced.observer_node_id, hex::encode(A));

        let behind = network_status(GetinfoResponse {
            warning_lightningd_sync: Some("Still loading latest blocks".to_string()),
            ..provider_info()
        });
        assert!(!behind.synced);
        assert_eq!(
            behind.warnings,
            vec!["Still loading latest blocks".to_string()]
        );
    }

    #[tokio::test]
    async fn assets_carry_their_reference_price() {
        let svc = service(FakeNode::default(), None);
        let assets = svc
            .list_assets(Request::new(ListAssetsRequest {}))
            .await
            .unwrap()
            .into_inner()
            .assets;
        assert_eq!(assets.len(), 2);
        let usdt = assets.iter().find(|a| a.id == "usdt").unwrap();
        let price = usdt.price.as_ref().unwrap();
        assert_eq!((price.from_asset.as_str(), price.rate_ppm), ("lbtc", 1_000));
        // L-BTC is bought with usdt by the reverse pair.
        let lbtc = assets.iter().find(|a| a.id == "lbtc").unwrap();
        assert_eq!(lbtc.price.as_ref().unwrap().from_asset, "usdt");
    }

    #[tokio::test]
    async fn no_swap_service_means_no_providers() {
        let svc = service(FakeNode::default(), None);
        let providers = svc
            .list_swap_providers(Request::new(ListSwapProvidersRequest {}))
            .await
            .unwrap()
            .into_inner()
            .providers;
        assert!(providers.is_empty());
    }

    #[tokio::test]
    async fn swap_provider_lists_every_pair_with_its_alias() {
        let node = FakeNode {
            info: provider_info(),
            ..Default::default()
        };
        let svc = service(node, Some(&hex::encode(A)));
        let providers = svc
            .list_swap_providers(Request::new(ListSwapProvidersRequest {}))
            .await
            .unwrap()
            .into_inner()
            .providers;
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].alias.as_deref(), Some("swap"));
        assert_eq!(providers[0].pairs.len(), 2);
    }

    #[tokio::test]
    async fn trace_rejects_a_malformed_hash() {
        let svc = service(FakeNode::default(), None);
        for bad in ["", "abc", &"zz".repeat(32)] {
            let err = svc
                .get_swap_trace(Request::new(GetSwapTraceRequest {
                    payment_hash: bad.to_string(),
                }))
                .await
                .unwrap_err();
            assert_eq!(err.code(), tonic::Code::InvalidArgument, "{bad:?}");
        }
    }

    #[tokio::test]
    async fn trace_of_an_unknown_swap_is_not_found() {
        let svc = service(FakeNode::default(), None);
        let err = svc
            .get_swap_trace(Request::new(GetSwapTraceRequest {
                payment_hash: HASH.to_string(),
            }))
            .await
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::NotFound);
    }

    #[tokio::test]
    async fn complete_swap_shows_both_legs_and_the_leg2_fee() {
        let node = FakeNode {
            info: provider_info(),
            record: Some(record("complete", Some(&hex::encode(A)))),
            invoice: Some(invoice(100_000)),
            htlc: Some(ListhtlcsHtlcs {
                amount_msat: msat(103_000),
                expiry: 1300,
                direction: ListhtlcsHtlcsDirection::In as i32,
                ..Default::default()
            }),
            parts: vec![
                part(60_400, ListsendpaysPaymentsStatus::Complete, 1_700_000_200),
                part(40_200, ListsendpaysPaymentsStatus::Complete, 1_700_000_201),
                part(50_000, ListsendpaysPaymentsStatus::Failed, 1_700_000_150),
            ],
            ..Default::default()
        };
        let svc = service(node, None);
        // Upper case is accepted and normalised.
        let trace = svc
            .get_swap_trace(Request::new(GetSwapTraceRequest {
                payment_hash: HASH.to_uppercase(),
            }))
            .await
            .unwrap()
            .into_inner();

        assert_eq!(trace.payment_hash, HASH);
        assert_eq!(trace.state, SwapState::Complete as i32);
        assert_eq!(trace.provider_node_id, hex::encode(A));
        assert_eq!(trace.started_at, Some(1_700_000_100));
        let leg1 = trace.leg1.unwrap();
        assert_eq!(leg1.asset, "lbtc");
        assert_eq!(leg1.amount_msat, Some(103_000));
        assert_eq!(leg1.cltv, Some(1300));
        assert_eq!(leg1.status, LegStatus::Complete as i32);
        let leg2 = trace.leg2.unwrap();
        assert_eq!(leg2.asset, "usdt");
        assert_eq!(leg2.amount_msat, Some(100_000));
        // Only the complete parts count: 60_400 + 40_200 - 100_000.
        assert_eq!(leg2.fee_msat, Some(600));
        assert_eq!(leg2.cltv, Some(18));
        assert_eq!(leg2.completed_at, Some(1_700_000_201));
    }

    #[tokio::test]
    async fn leg2_paid_by_another_node_is_not_looked_up_here() {
        let node = FakeNode {
            info: provider_info(),
            record: Some(record("paying", Some(&hex::encode(B)))),
            invoice: Some(invoice(100_000)),
            ..Default::default()
        };
        let svc = service(node, None);
        let trace = svc
            .get_swap_trace(Request::new(GetSwapTraceRequest {
                payment_hash: HASH.to_string(),
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(*svc.node.send_pays_calls.lock().unwrap(), 0);
        assert_eq!(trace.state, SwapState::Paying as i32);
        let leg2 = trace.leg2.unwrap();
        assert_eq!(leg2.status, LegStatus::Pending as i32);
        assert_eq!(leg2.fee_msat, None);
        // No HTLC left on the node: leg 1's amount is simply unknown.
        assert_eq!(trace.leg1.unwrap().amount_msat, None);
    }

    #[test]
    fn trace_never_carries_the_preimage_or_the_invoice() {
        let rec: SwapRecord = serde_json::from_str(&record("complete", None)).unwrap();
        let trace = build_trace(
            HASH.to_string(),
            hex::encode(A),
            &rec,
            Some(&invoice(1)),
            None,
            &[part(1, ListsendpaysPaymentsStatus::Complete, 1)],
        );
        let debug = format!("{trace:?}");
        assert!(!debug.contains(&"ff".repeat(32)), "preimage leaked");
        assert!(!debug.contains("lntb"), "invoice leaked");
    }
}
