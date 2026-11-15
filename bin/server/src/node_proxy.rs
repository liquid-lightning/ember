// Generated once from proto/cln/node.proto's `service Node` RPC list.
// Each method forwards to the real node selected by `client_for`;
// the request/response types are the vendored CLN ones, so no field
// translation happens here beyond stripping the caller's own metadata.
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use domain::registry::{NodeRecord, Registry};
use futures_core::Stream;
use proto::cln::node_client::NodeClient;
use proto::cln::node_server::Node;
use proto::cln::*;
use scheduler::NodeScheduler;
use tonic::transport::Channel;
use tonic::{Request, Response, Status};

use crate::auth;
use crate::channel_cache::ChannelCache;

pub struct NodeProxy {
    registry: Registry,
    channels: Arc<ChannelCache>,
    k8s: NodeScheduler,
    wake_timeout: Duration,
}

impl NodeProxy {
    pub fn new(
        registry: Registry,
        channels: Arc<ChannelCache>,
        k8s: NodeScheduler,
        wake_timeout: Duration,
    ) -> Self {
        Self {
            registry,
            channels,
            k8s,
            wake_timeout,
        }
    }

    /// Resolves the node the caller's own device certificate identifies
    /// (see `auth::device_node_id`), waking it first if it's been idled
    /// down, and returns a client connected to it.
    async fn client_for<T>(&self, request: &Request<T>) -> Result<NodeClient<Channel>, Status> {
        let id = auth::device_node_id(request)?;
        let node = self
            .registry
            .get(id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?
            .ok_or_else(|| Status::not_found("no node registered for this device"))?;

        // The registry's *stored* phase, not a live k8s call — checking
        // live phase on every single proxied RPC would add a k8s API round
        // trip to the hot path. This is only correct as long as `wake`
        // below and the idle reaper (`idle_reaper.rs`) keep it in sync.
        if node.phase == "stopped" {
            self.wake(&node).await?;
        }

        // Best-effort: counts this call as activity whether the node was
        // already running or was just woken, so a freshly-woken node isn't
        // immediately eligible for the next reaper tick.
        let _ = self.registry.touch_activity(id).await;

        let channel = self.channels.get_or_connect(&node.grpc_addr).await?;
        Ok(NodeClient::new(channel))
    }

    /// Scales `node`'s StatefulSet back to 1 replica and blocks until
    /// CLN's gRPC port is accepting connections again. `node.grpc_addr` is
    /// the StatefulSet's own Service DNS name, not a pod IP, so it's still
    /// correct after this returns — no re-fetch needed.
    async fn wake(&self, node: &NodeRecord) -> Result<(), Status> {
        let node_id = node.id.to_string();
        self.k8s
            .scale(&node_id, &node.namespace, 1)
            .await
            .map_err(|e| Status::unavailable(format!("waking node: {e}")))?;
        self.k8s
            .wait_ready(&node_id, &node.namespace, self.wake_timeout)
            .await
            .map_err(|e| Status::unavailable(format!("node did not wake up in time: {e}")))?;
        self.channels.evict(&node.grpc_addr);
        let _ = self.registry.set_phase(node.id, "running").await;
        Ok(())
    }
}

#[tonic::async_trait]
impl Node for NodeProxy {
    async fn getinfo(
        &self,
        request: Request<GetinfoRequest>,
    ) -> Result<Response<GetinfoResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.getinfo(request.into_inner()).await
    }

    async fn list_peers(
        &self,
        request: Request<ListpeersRequest>,
    ) -> Result<Response<ListpeersResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_peers(request.into_inner()).await
    }

    async fn list_funds(
        &self,
        request: Request<ListfundsRequest>,
    ) -> Result<Response<ListfundsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_funds(request.into_inner()).await
    }

    async fn send_pay(
        &self,
        request: Request<SendpayRequest>,
    ) -> Result<Response<SendpayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_pay(request.into_inner()).await
    }

    async fn list_channels(
        &self,
        request: Request<ListchannelsRequest>,
    ) -> Result<Response<ListchannelsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_channels(request.into_inner()).await
    }

    async fn add_gossip(
        &self,
        request: Request<AddgossipRequest>,
    ) -> Result<Response<AddgossipResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.add_gossip(request.into_inner()).await
    }

    async fn add_psbt_output(
        &self,
        request: Request<AddpsbtoutputRequest>,
    ) -> Result<Response<AddpsbtoutputResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.add_psbt_output(request.into_inner()).await
    }

    async fn auto_clean_once(
        &self,
        request: Request<AutocleanonceRequest>,
    ) -> Result<Response<AutocleanonceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.auto_clean_once(request.into_inner()).await
    }

    async fn auto_clean_status(
        &self,
        request: Request<AutocleanstatusRequest>,
    ) -> Result<Response<AutocleanstatusResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.auto_clean_status(request.into_inner()).await
    }

    async fn check_message(
        &self,
        request: Request<CheckmessageRequest>,
    ) -> Result<Response<CheckmessageResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.check_message(request.into_inner()).await
    }

    async fn close(
        &self,
        request: Request<CloseRequest>,
    ) -> Result<Response<CloseResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.close(request.into_inner()).await
    }

    async fn connect_peer(
        &self,
        request: Request<ConnectRequest>,
    ) -> Result<Response<ConnectResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.connect_peer(request.into_inner()).await
    }

    async fn create_invoice(
        &self,
        request: Request<CreateinvoiceRequest>,
    ) -> Result<Response<CreateinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.create_invoice(request.into_inner()).await
    }

    async fn datastore(
        &self,
        request: Request<DatastoreRequest>,
    ) -> Result<Response<DatastoreResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.datastore(request.into_inner()).await
    }

    async fn datastore_usage(
        &self,
        request: Request<DatastoreusageRequest>,
    ) -> Result<Response<DatastoreusageResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.datastore_usage(request.into_inner()).await
    }

    async fn create_onion(
        &self,
        request: Request<CreateonionRequest>,
    ) -> Result<Response<CreateonionResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.create_onion(request.into_inner()).await
    }

    async fn del_datastore(
        &self,
        request: Request<DeldatastoreRequest>,
    ) -> Result<Response<DeldatastoreResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.del_datastore(request.into_inner()).await
    }

    async fn del_invoice(
        &self,
        request: Request<DelinvoiceRequest>,
    ) -> Result<Response<DelinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.del_invoice(request.into_inner()).await
    }

    async fn dev_forget_channel(
        &self,
        request: Request<DevforgetchannelRequest>,
    ) -> Result<Response<DevforgetchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.dev_forget_channel(request.into_inner()).await
    }

    async fn emergency_recover(
        &self,
        request: Request<EmergencyrecoverRequest>,
    ) -> Result<Response<EmergencyrecoverResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.emergency_recover(request.into_inner()).await
    }

    async fn get_emergency_recover_data(
        &self,
        request: Request<GetemergencyrecoverdataRequest>,
    ) -> Result<Response<GetemergencyrecoverdataResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client
            .get_emergency_recover_data(request.into_inner())
            .await
    }

    async fn expose_secret(
        &self,
        request: Request<ExposesecretRequest>,
    ) -> Result<Response<ExposesecretResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.expose_secret(request.into_inner()).await
    }

    async fn recover(
        &self,
        request: Request<RecoverRequest>,
    ) -> Result<Response<RecoverResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.recover(request.into_inner()).await
    }

    async fn recover_channel(
        &self,
        request: Request<RecoverchannelRequest>,
    ) -> Result<Response<RecoverchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.recover_channel(request.into_inner()).await
    }

    async fn invoice(
        &self,
        request: Request<InvoiceRequest>,
    ) -> Result<Response<InvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.invoice(request.into_inner()).await
    }

    async fn create_invoice_request(
        &self,
        request: Request<InvoicerequestRequest>,
    ) -> Result<Response<InvoicerequestResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.create_invoice_request(request.into_inner()).await
    }

    async fn disable_invoice_request(
        &self,
        request: Request<DisableinvoicerequestRequest>,
    ) -> Result<Response<DisableinvoicerequestResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.disable_invoice_request(request.into_inner()).await
    }

    async fn list_invoice_requests(
        &self,
        request: Request<ListinvoicerequestsRequest>,
    ) -> Result<Response<ListinvoicerequestsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_invoice_requests(request.into_inner()).await
    }

    async fn list_datastore(
        &self,
        request: Request<ListdatastoreRequest>,
    ) -> Result<Response<ListdatastoreResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_datastore(request.into_inner()).await
    }

    async fn list_invoices(
        &self,
        request: Request<ListinvoicesRequest>,
    ) -> Result<Response<ListinvoicesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_invoices(request.into_inner()).await
    }

    async fn send_onion(
        &self,
        request: Request<SendonionRequest>,
    ) -> Result<Response<SendonionResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_onion(request.into_inner()).await
    }

    async fn list_send_pays(
        &self,
        request: Request<ListsendpaysRequest>,
    ) -> Result<Response<ListsendpaysResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_send_pays(request.into_inner()).await
    }

    async fn list_transactions(
        &self,
        request: Request<ListtransactionsRequest>,
    ) -> Result<Response<ListtransactionsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_transactions(request.into_inner()).await
    }

    async fn make_secret(
        &self,
        request: Request<MakesecretRequest>,
    ) -> Result<Response<MakesecretResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.make_secret(request.into_inner()).await
    }

    async fn pay(&self, request: Request<PayRequest>) -> Result<Response<PayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.pay(request.into_inner()).await
    }

    async fn list_nodes(
        &self,
        request: Request<ListnodesRequest>,
    ) -> Result<Response<ListnodesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_nodes(request.into_inner()).await
    }

    async fn wait_any_invoice(
        &self,
        request: Request<WaitanyinvoiceRequest>,
    ) -> Result<Response<WaitanyinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.wait_any_invoice(request.into_inner()).await
    }

    async fn wait_invoice(
        &self,
        request: Request<WaitinvoiceRequest>,
    ) -> Result<Response<WaitinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.wait_invoice(request.into_inner()).await
    }

    async fn wait_send_pay(
        &self,
        request: Request<WaitsendpayRequest>,
    ) -> Result<Response<WaitsendpayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.wait_send_pay(request.into_inner()).await
    }

    async fn new_addr(
        &self,
        request: Request<NewaddrRequest>,
    ) -> Result<Response<NewaddrResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.new_addr(request.into_inner()).await
    }

    async fn withdraw(
        &self,
        request: Request<WithdrawRequest>,
    ) -> Result<Response<WithdrawResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.withdraw(request.into_inner()).await
    }

    async fn key_send(
        &self,
        request: Request<KeysendRequest>,
    ) -> Result<Response<KeysendResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.key_send(request.into_inner()).await
    }

    async fn fund_psbt(
        &self,
        request: Request<FundpsbtRequest>,
    ) -> Result<Response<FundpsbtResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fund_psbt(request.into_inner()).await
    }

    async fn send_psbt(
        &self,
        request: Request<SendpsbtRequest>,
    ) -> Result<Response<SendpsbtResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_psbt(request.into_inner()).await
    }

    async fn sign_psbt(
        &self,
        request: Request<SignpsbtRequest>,
    ) -> Result<Response<SignpsbtResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.sign_psbt(request.into_inner()).await
    }

    async fn utxo_psbt(
        &self,
        request: Request<UtxopsbtRequest>,
    ) -> Result<Response<UtxopsbtResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.utxo_psbt(request.into_inner()).await
    }

    async fn tx_discard(
        &self,
        request: Request<TxdiscardRequest>,
    ) -> Result<Response<TxdiscardResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.tx_discard(request.into_inner()).await
    }

    async fn tx_prepare(
        &self,
        request: Request<TxprepareRequest>,
    ) -> Result<Response<TxprepareResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.tx_prepare(request.into_inner()).await
    }

    async fn tx_send(
        &self,
        request: Request<TxsendRequest>,
    ) -> Result<Response<TxsendResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.tx_send(request.into_inner()).await
    }

    async fn list_peer_channels(
        &self,
        request: Request<ListpeerchannelsRequest>,
    ) -> Result<Response<ListpeerchannelsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_peer_channels(request.into_inner()).await
    }

    async fn list_closed_channels(
        &self,
        request: Request<ListclosedchannelsRequest>,
    ) -> Result<Response<ListclosedchannelsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_closed_channels(request.into_inner()).await
    }

    async fn decode(
        &self,
        request: Request<DecodeRequest>,
    ) -> Result<Response<DecodeResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.decode(request.into_inner()).await
    }

    async fn del_pay(
        &self,
        request: Request<DelpayRequest>,
    ) -> Result<Response<DelpayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.del_pay(request.into_inner()).await
    }

    async fn del_forward(
        &self,
        request: Request<DelforwardRequest>,
    ) -> Result<Response<DelforwardResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.del_forward(request.into_inner()).await
    }

    async fn disable_offer(
        &self,
        request: Request<DisableofferRequest>,
    ) -> Result<Response<DisableofferResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.disable_offer(request.into_inner()).await
    }

    async fn enable_offer(
        &self,
        request: Request<EnableofferRequest>,
    ) -> Result<Response<EnableofferResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.enable_offer(request.into_inner()).await
    }

    async fn disconnect(
        &self,
        request: Request<DisconnectRequest>,
    ) -> Result<Response<DisconnectResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.disconnect(request.into_inner()).await
    }

    async fn feerates(
        &self,
        request: Request<FeeratesRequest>,
    ) -> Result<Response<FeeratesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.feerates(request.into_inner()).await
    }

    async fn fetch_bip353(
        &self,
        request: Request<Fetchbip353Request>,
    ) -> Result<Response<Fetchbip353Response>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fetch_bip353(request.into_inner()).await
    }

    async fn fetch_invoice(
        &self,
        request: Request<FetchinvoiceRequest>,
    ) -> Result<Response<FetchinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fetch_invoice(request.into_inner()).await
    }

    async fn cancel_recurring_invoice(
        &self,
        request: Request<CancelrecurringinvoiceRequest>,
    ) -> Result<Response<CancelrecurringinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.cancel_recurring_invoice(request.into_inner()).await
    }

    async fn fund_channel_cancel(
        &self,
        request: Request<FundchannelCancelRequest>,
    ) -> Result<Response<FundchannelCancelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fund_channel_cancel(request.into_inner()).await
    }

    async fn fund_channel_complete(
        &self,
        request: Request<FundchannelCompleteRequest>,
    ) -> Result<Response<FundchannelCompleteResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fund_channel_complete(request.into_inner()).await
    }

    async fn fund_channel(
        &self,
        request: Request<FundchannelRequest>,
    ) -> Result<Response<FundchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fund_channel(request.into_inner()).await
    }

    async fn fund_channel_start(
        &self,
        request: Request<FundchannelStartRequest>,
    ) -> Result<Response<FundchannelStartResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.fund_channel_start(request.into_inner()).await
    }

    async fn get_log(
        &self,
        request: Request<GetlogRequest>,
    ) -> Result<Response<GetlogResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.get_log(request.into_inner()).await
    }

    async fn funder_update(
        &self,
        request: Request<FunderupdateRequest>,
    ) -> Result<Response<FunderupdateResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.funder_update(request.into_inner()).await
    }

    async fn get_route(
        &self,
        request: Request<GetrouteRequest>,
    ) -> Result<Response<GetrouteResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.get_route(request.into_inner()).await
    }

    async fn list_addresses(
        &self,
        request: Request<ListaddressesRequest>,
    ) -> Result<Response<ListaddressesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_addresses(request.into_inner()).await
    }

    async fn list_forwards(
        &self,
        request: Request<ListforwardsRequest>,
    ) -> Result<Response<ListforwardsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_forwards(request.into_inner()).await
    }

    async fn list_offers(
        &self,
        request: Request<ListoffersRequest>,
    ) -> Result<Response<ListoffersResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_offers(request.into_inner()).await
    }

    async fn list_pays(
        &self,
        request: Request<ListpaysRequest>,
    ) -> Result<Response<ListpaysResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_pays(request.into_inner()).await
    }

    async fn list_htlcs(
        &self,
        request: Request<ListhtlcsRequest>,
    ) -> Result<Response<ListhtlcsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_htlcs(request.into_inner()).await
    }

    async fn multi_fund_channel(
        &self,
        request: Request<MultifundchannelRequest>,
    ) -> Result<Response<MultifundchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.multi_fund_channel(request.into_inner()).await
    }

    async fn multi_withdraw(
        &self,
        request: Request<MultiwithdrawRequest>,
    ) -> Result<Response<MultiwithdrawResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.multi_withdraw(request.into_inner()).await
    }

    async fn offer(
        &self,
        request: Request<OfferRequest>,
    ) -> Result<Response<OfferResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.offer(request.into_inner()).await
    }

    async fn open_channel_abort(
        &self,
        request: Request<OpenchannelAbortRequest>,
    ) -> Result<Response<OpenchannelAbortResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.open_channel_abort(request.into_inner()).await
    }

    async fn open_channel_bump(
        &self,
        request: Request<OpenchannelBumpRequest>,
    ) -> Result<Response<OpenchannelBumpResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.open_channel_bump(request.into_inner()).await
    }

    async fn open_channel_init(
        &self,
        request: Request<OpenchannelInitRequest>,
    ) -> Result<Response<OpenchannelInitResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.open_channel_init(request.into_inner()).await
    }

    async fn open_channel_signed(
        &self,
        request: Request<OpenchannelSignedRequest>,
    ) -> Result<Response<OpenchannelSignedResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.open_channel_signed(request.into_inner()).await
    }

    async fn open_channel_update(
        &self,
        request: Request<OpenchannelUpdateRequest>,
    ) -> Result<Response<OpenchannelUpdateResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.open_channel_update(request.into_inner()).await
    }

    async fn ping(&self, request: Request<PingRequest>) -> Result<Response<PingResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ping(request.into_inner()).await
    }

    async fn plugin(
        &self,
        request: Request<PluginRequest>,
    ) -> Result<Response<PluginResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.plugin(request.into_inner()).await
    }

    async fn rene_pay_status(
        &self,
        request: Request<RenepaystatusRequest>,
    ) -> Result<Response<RenepaystatusResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.rene_pay_status(request.into_inner()).await
    }

    async fn rene_pay(
        &self,
        request: Request<RenepayRequest>,
    ) -> Result<Response<RenepayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.rene_pay(request.into_inner()).await
    }

    async fn reserve_inputs(
        &self,
        request: Request<ReserveinputsRequest>,
    ) -> Result<Response<ReserveinputsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.reserve_inputs(request.into_inner()).await
    }

    async fn send_custom_msg(
        &self,
        request: Request<SendcustommsgRequest>,
    ) -> Result<Response<SendcustommsgResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_custom_msg(request.into_inner()).await
    }

    async fn send_invoice(
        &self,
        request: Request<SendinvoiceRequest>,
    ) -> Result<Response<SendinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_invoice(request.into_inner()).await
    }

    async fn set_channel(
        &self,
        request: Request<SetchannelRequest>,
    ) -> Result<Response<SetchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.set_channel(request.into_inner()).await
    }

    async fn set_config(
        &self,
        request: Request<SetconfigRequest>,
    ) -> Result<Response<SetconfigResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.set_config(request.into_inner()).await
    }

    async fn set_psbt_version(
        &self,
        request: Request<SetpsbtversionRequest>,
    ) -> Result<Response<SetpsbtversionResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.set_psbt_version(request.into_inner()).await
    }

    async fn sign_invoice(
        &self,
        request: Request<SigninvoiceRequest>,
    ) -> Result<Response<SigninvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.sign_invoice(request.into_inner()).await
    }

    async fn sign_message(
        &self,
        request: Request<SignmessageRequest>,
    ) -> Result<Response<SignmessageResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.sign_message(request.into_inner()).await
    }

    async fn splice_init(
        &self,
        request: Request<SpliceInitRequest>,
    ) -> Result<Response<SpliceInitResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.splice_init(request.into_inner()).await
    }

    async fn splice_signed(
        &self,
        request: Request<SpliceSignedRequest>,
    ) -> Result<Response<SpliceSignedResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.splice_signed(request.into_inner()).await
    }

    async fn splice_update(
        &self,
        request: Request<SpliceUpdateRequest>,
    ) -> Result<Response<SpliceUpdateResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.splice_update(request.into_inner()).await
    }

    async fn splice_in(
        &self,
        request: Request<SpliceinRequest>,
    ) -> Result<Response<SpliceinResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.splice_in(request.into_inner()).await
    }

    async fn splice_out(
        &self,
        request: Request<SpliceoutRequest>,
    ) -> Result<Response<SpliceoutResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.splice_out(request.into_inner()).await
    }

    async fn dev_splice(
        &self,
        request: Request<DevspliceRequest>,
    ) -> Result<Response<DevspliceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.dev_splice(request.into_inner()).await
    }

    async fn unreserve_inputs(
        &self,
        request: Request<UnreserveinputsRequest>,
    ) -> Result<Response<UnreserveinputsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.unreserve_inputs(request.into_inner()).await
    }

    async fn upgrade_wallet(
        &self,
        request: Request<UpgradewalletRequest>,
    ) -> Result<Response<UpgradewalletResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.upgrade_wallet(request.into_inner()).await
    }

    async fn wait_block_height(
        &self,
        request: Request<WaitblockheightRequest>,
    ) -> Result<Response<WaitblockheightResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.wait_block_height(request.into_inner()).await
    }

    async fn wait(&self, request: Request<WaitRequest>) -> Result<Response<WaitResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.wait(request.into_inner()).await
    }

    async fn list_configs(
        &self,
        request: Request<ListconfigsRequest>,
    ) -> Result<Response<ListconfigsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_configs(request.into_inner()).await
    }

    async fn stop(&self, request: Request<StopRequest>) -> Result<Response<StopResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.stop(request.into_inner()).await
    }

    async fn help(&self, request: Request<HelpRequest>) -> Result<Response<HelpResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.help(request.into_inner()).await
    }

    async fn pre_approve_keysend(
        &self,
        request: Request<PreapprovekeysendRequest>,
    ) -> Result<Response<PreapprovekeysendResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.pre_approve_keysend(request.into_inner()).await
    }

    async fn pre_approve_invoice(
        &self,
        request: Request<PreapproveinvoiceRequest>,
    ) -> Result<Response<PreapproveinvoiceResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.pre_approve_invoice(request.into_inner()).await
    }

    async fn static_backup(
        &self,
        request: Request<StaticbackupRequest>,
    ) -> Result<Response<StaticbackupResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.static_backup(request.into_inner()).await
    }

    async fn bkpr_channels_apy(
        &self,
        request: Request<BkprchannelsapyRequest>,
    ) -> Result<Response<BkprchannelsapyResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_channels_apy(request.into_inner()).await
    }

    async fn bkpr_dump_income_csv(
        &self,
        request: Request<BkprdumpincomecsvRequest>,
    ) -> Result<Response<BkprdumpincomecsvResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_dump_income_csv(request.into_inner()).await
    }

    async fn bkpr_inspect(
        &self,
        request: Request<BkprinspectRequest>,
    ) -> Result<Response<BkprinspectResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_inspect(request.into_inner()).await
    }

    async fn bkpr_list_account_events(
        &self,
        request: Request<BkprlistaccounteventsRequest>,
    ) -> Result<Response<BkprlistaccounteventsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_list_account_events(request.into_inner()).await
    }

    async fn bkpr_list_balances(
        &self,
        request: Request<BkprlistbalancesRequest>,
    ) -> Result<Response<BkprlistbalancesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_list_balances(request.into_inner()).await
    }

    async fn bkpr_list_income(
        &self,
        request: Request<BkprlistincomeRequest>,
    ) -> Result<Response<BkprlistincomeResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_list_income(request.into_inner()).await
    }

    async fn bkpr_edit_description_by_payment_id(
        &self,
        request: Request<BkpreditdescriptionbypaymentidRequest>,
    ) -> Result<Response<BkpreditdescriptionbypaymentidResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client
            .bkpr_edit_description_by_payment_id(request.into_inner())
            .await
    }

    async fn bkpr_edit_description_by_outpoint(
        &self,
        request: Request<BkpreditdescriptionbyoutpointRequest>,
    ) -> Result<Response<BkpreditdescriptionbyoutpointResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client
            .bkpr_edit_description_by_outpoint(request.into_inner())
            .await
    }

    async fn bkpr_report(
        &self,
        request: Request<BkprreportRequest>,
    ) -> Result<Response<BkprreportResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.bkpr_report(request.into_inner()).await
    }

    async fn blacklist_rune(
        &self,
        request: Request<BlacklistruneRequest>,
    ) -> Result<Response<BlacklistruneResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.blacklist_rune(request.into_inner()).await
    }

    async fn check_rune(
        &self,
        request: Request<CheckruneRequest>,
    ) -> Result<Response<CheckruneResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.check_rune(request.into_inner()).await
    }

    async fn create_rune(
        &self,
        request: Request<CreateruneRequest>,
    ) -> Result<Response<CreateruneResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.create_rune(request.into_inner()).await
    }

    async fn show_runes(
        &self,
        request: Request<ShowrunesRequest>,
    ) -> Result<Response<ShowrunesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.show_runes(request.into_inner()).await
    }

    async fn ask_rene_unreserve(
        &self,
        request: Request<AskreneunreserveRequest>,
    ) -> Result<Response<AskreneunreserveResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_unreserve(request.into_inner()).await
    }

    async fn ask_rene_list_layers(
        &self,
        request: Request<AskrenelistlayersRequest>,
    ) -> Result<Response<AskrenelistlayersResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_list_layers(request.into_inner()).await
    }

    async fn ask_rene_create_layer(
        &self,
        request: Request<AskrenecreatelayerRequest>,
    ) -> Result<Response<AskrenecreatelayerResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_create_layer(request.into_inner()).await
    }

    async fn ask_rene_remove_layer(
        &self,
        request: Request<AskreneremovelayerRequest>,
    ) -> Result<Response<AskreneremovelayerResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_remove_layer(request.into_inner()).await
    }

    async fn ask_rene_remove_channel_update(
        &self,
        request: Request<AskreneremovechannelupdateRequest>,
    ) -> Result<Response<AskreneremovechannelupdateResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client
            .ask_rene_remove_channel_update(request.into_inner())
            .await
    }

    async fn ask_rene_reserve(
        &self,
        request: Request<AskrenereserveRequest>,
    ) -> Result<Response<AskrenereserveResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_reserve(request.into_inner()).await
    }

    async fn ask_rene_age(
        &self,
        request: Request<AskreneageRequest>,
    ) -> Result<Response<AskreneageResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_age(request.into_inner()).await
    }

    async fn get_routes(
        &self,
        request: Request<GetroutesRequest>,
    ) -> Result<Response<GetroutesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.get_routes(request.into_inner()).await
    }

    async fn ask_rene_disable_node(
        &self,
        request: Request<AskrenedisablenodeRequest>,
    ) -> Result<Response<AskrenedisablenodeResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_disable_node(request.into_inner()).await
    }

    async fn ask_rene_inform_channel(
        &self,
        request: Request<AskreneinformchannelRequest>,
    ) -> Result<Response<AskreneinformchannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_inform_channel(request.into_inner()).await
    }

    async fn ask_rene_create_channel(
        &self,
        request: Request<AskrenecreatechannelRequest>,
    ) -> Result<Response<AskrenecreatechannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_create_channel(request.into_inner()).await
    }

    async fn ask_rene_update_channel(
        &self,
        request: Request<AskreneupdatechannelRequest>,
    ) -> Result<Response<AskreneupdatechannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_update_channel(request.into_inner()).await
    }

    async fn ask_rene_bias_channel(
        &self,
        request: Request<AskrenebiaschannelRequest>,
    ) -> Result<Response<AskrenebiaschannelResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.ask_rene_bias_channel(request.into_inner()).await
    }

    async fn askrene_bias_node(
        &self,
        request: Request<AskrenebiasnodeRequest>,
    ) -> Result<Response<AskrenebiasnodeResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.askrene_bias_node(request.into_inner()).await
    }

    async fn ask_rene_list_reservations(
        &self,
        request: Request<AskrenelistreservationsRequest>,
    ) -> Result<Response<AskrenelistreservationsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client
            .ask_rene_list_reservations(request.into_inner())
            .await
    }

    async fn inject_payment_onion(
        &self,
        request: Request<InjectpaymentonionRequest>,
    ) -> Result<Response<InjectpaymentonionResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.inject_payment_onion(request.into_inner()).await
    }

    async fn inject_onion_message(
        &self,
        request: Request<InjectonionmessageRequest>,
    ) -> Result<Response<InjectonionmessageResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.inject_onion_message(request.into_inner()).await
    }

    async fn xpay(&self, request: Request<XpayRequest>) -> Result<Response<XpayResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.xpay(request.into_inner()).await
    }

    async fn sign_message_with_key(
        &self,
        request: Request<SignmessagewithkeyRequest>,
    ) -> Result<Response<SignmessagewithkeyResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.sign_message_with_key(request.into_inner()).await
    }

    async fn list_channel_moves(
        &self,
        request: Request<ListchannelmovesRequest>,
    ) -> Result<Response<ListchannelmovesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_channel_moves(request.into_inner()).await
    }

    async fn list_chain_moves(
        &self,
        request: Request<ListchainmovesRequest>,
    ) -> Result<Response<ListchainmovesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_chain_moves(request.into_inner()).await
    }

    async fn list_network_events(
        &self,
        request: Request<ListnetworkeventsRequest>,
    ) -> Result<Response<ListnetworkeventsResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_network_events(request.into_inner()).await
    }

    async fn del_network_event(
        &self,
        request: Request<DelnetworkeventRequest>,
    ) -> Result<Response<DelnetworkeventResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.del_network_event(request.into_inner()).await
    }

    async fn clnrest_register_path(
        &self,
        request: Request<ClnrestregisterpathRequest>,
    ) -> Result<Response<ClnrestregisterpathResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.clnrest_register_path(request.into_inner()).await
    }

    async fn list_currency_rates(
        &self,
        request: Request<ListcurrencyratesRequest>,
    ) -> Result<Response<ListcurrencyratesResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.list_currency_rates(request.into_inner()).await
    }

    async fn currency_convert(
        &self,
        request: Request<CurrencyconvertRequest>,
    ) -> Result<Response<CurrencyconvertResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.currency_convert(request.into_inner()).await
    }

    async fn currency_rate(
        &self,
        request: Request<CurrencyrateRequest>,
    ) -> Result<Response<CurrencyrateResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.currency_rate(request.into_inner()).await
    }

    async fn send_amount(
        &self,
        request: Request<SendamountRequest>,
    ) -> Result<Response<SendamountResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.send_amount(request.into_inner()).await
    }

    async fn create_proof(
        &self,
        request: Request<CreateproofRequest>,
    ) -> Result<Response<CreateproofResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.create_proof(request.into_inner()).await
    }

    async fn xkeysend(
        &self,
        request: Request<XkeysendRequest>,
    ) -> Result<Response<XkeysendResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.xkeysend(request.into_inner()).await
    }

    async fn graceful(
        &self,
        request: Request<GracefulRequest>,
    ) -> Result<Response<GracefulResponse>, Status> {
        let mut client = self.client_for(&request).await?;
        client.graceful(request.into_inner()).await
    }

    type SubscribeBalanceSnapshotStream =
        Pin<Box<dyn Stream<Item = Result<BalanceSnapshotNotification, Status>> + Send + 'static>>;

    async fn subscribe_balance_snapshot(
        &self,
        request: Request<StreamBalanceSnapshotRequest>,
    ) -> Result<Response<Self::SubscribeBalanceSnapshotStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_balance_snapshot(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeBlockAddedStream =
        Pin<Box<dyn Stream<Item = Result<BlockAddedNotification, Status>> + Send + 'static>>;

    async fn subscribe_block_added(
        &self,
        request: Request<StreamBlockAddedRequest>,
    ) -> Result<Response<Self::SubscribeBlockAddedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_block_added(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeChannelOpenFailedStream =
        Pin<Box<dyn Stream<Item = Result<ChannelOpenFailedNotification, Status>> + Send + 'static>>;

    async fn subscribe_channel_open_failed(
        &self,
        request: Request<StreamChannelOpenFailedRequest>,
    ) -> Result<Response<Self::SubscribeChannelOpenFailedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_channel_open_failed(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeChannelOpenedStream =
        Pin<Box<dyn Stream<Item = Result<ChannelOpenedNotification, Status>> + Send + 'static>>;

    async fn subscribe_channel_opened(
        &self,
        request: Request<StreamChannelOpenedRequest>,
    ) -> Result<Response<Self::SubscribeChannelOpenedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_channel_opened(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeChannelStateChangedStream = Pin<
        Box<dyn Stream<Item = Result<ChannelStateChangedNotification, Status>> + Send + 'static>,
    >;

    async fn subscribe_channel_state_changed(
        &self,
        request: Request<StreamChannelStateChangedRequest>,
    ) -> Result<Response<Self::SubscribeChannelStateChangedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_channel_state_changed(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeConnectStream =
        Pin<Box<dyn Stream<Item = Result<PeerConnectNotification, Status>> + Send + 'static>>;

    async fn subscribe_connect(
        &self,
        request: Request<StreamConnectRequest>,
    ) -> Result<Response<Self::SubscribeConnectStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_connect(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeCoinMovementStream =
        Pin<Box<dyn Stream<Item = Result<CoinMovementNotification, Status>> + Send + 'static>>;

    async fn subscribe_coin_movement(
        &self,
        request: Request<StreamCoinMovementRequest>,
    ) -> Result<Response<Self::SubscribeCoinMovementStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_coin_movement(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeCustomMsgStream =
        Pin<Box<dyn Stream<Item = Result<CustomMsgNotification, Status>> + Send + 'static>>;

    async fn subscribe_custom_msg(
        &self,
        request: Request<StreamCustomMsgRequest>,
    ) -> Result<Response<Self::SubscribeCustomMsgStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_custom_msg(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeDeprecatedOneshotStream =
        Pin<Box<dyn Stream<Item = Result<DeprecatedOneshotNotification, Status>> + Send + 'static>>;

    async fn subscribe_deprecated_oneshot(
        &self,
        request: Request<StreamDeprecatedOneshotRequest>,
    ) -> Result<Response<Self::SubscribeDeprecatedOneshotStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_deprecated_oneshot(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeDisconnectStream =
        Pin<Box<dyn Stream<Item = Result<DisconnectNotification, Status>> + Send + 'static>>;

    async fn subscribe_disconnect(
        &self,
        request: Request<StreamDisconnectRequest>,
    ) -> Result<Response<Self::SubscribeDisconnectStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_disconnect(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeForwardEventStream =
        Pin<Box<dyn Stream<Item = Result<ForwardEventNotification, Status>> + Send + 'static>>;

    async fn subscribe_forward_event(
        &self,
        request: Request<StreamForwardEventRequest>,
    ) -> Result<Response<Self::SubscribeForwardEventStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_forward_event(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeInvoiceCreationStream =
        Pin<Box<dyn Stream<Item = Result<InvoiceCreationNotification, Status>> + Send + 'static>>;

    async fn subscribe_invoice_creation(
        &self,
        request: Request<StreamInvoiceCreationRequest>,
    ) -> Result<Response<Self::SubscribeInvoiceCreationStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_invoice_creation(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeInvoicePaymentStream =
        Pin<Box<dyn Stream<Item = Result<InvoicePaymentNotification, Status>> + Send + 'static>>;

    async fn subscribe_invoice_payment(
        &self,
        request: Request<StreamInvoicePaymentRequest>,
    ) -> Result<Response<Self::SubscribeInvoicePaymentStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_invoice_payment(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeLogStream =
        Pin<Box<dyn Stream<Item = Result<LogNotification, Status>> + Send + 'static>>;

    async fn subscribe_log(
        &self,
        request: Request<StreamLogRequest>,
    ) -> Result<Response<Self::SubscribeLogStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_log(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeOnionMessageForwardFailStream = Pin<
        Box<
            dyn Stream<Item = Result<OnionMessageForwardFailNotification, Status>> + Send + 'static,
        >,
    >;

    async fn subscribe_onion_message_forward_fail(
        &self,
        request: Request<StreamOnionMessageForwardFailRequest>,
    ) -> Result<Response<Self::SubscribeOnionMessageForwardFailStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_onion_message_forward_fail(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeOpenChannelPeerSigsStream = Pin<
        Box<dyn Stream<Item = Result<OpenChannelPeerSigsNotification, Status>> + Send + 'static>,
    >;

    async fn subscribe_open_channel_peer_sigs(
        &self,
        request: Request<StreamOpenChannelPeerSigsRequest>,
    ) -> Result<Response<Self::SubscribeOpenChannelPeerSigsStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_open_channel_peer_sigs(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribePluginStartedStream =
        Pin<Box<dyn Stream<Item = Result<PluginStartedNotification, Status>> + Send + 'static>>;

    async fn subscribe_plugin_started(
        &self,
        request: Request<StreamPluginStartedRequest>,
    ) -> Result<Response<Self::SubscribePluginStartedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_plugin_started(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribePluginStoppedStream =
        Pin<Box<dyn Stream<Item = Result<PluginStoppedNotification, Status>> + Send + 'static>>;

    async fn subscribe_plugin_stopped(
        &self,
        request: Request<StreamPluginStoppedRequest>,
    ) -> Result<Response<Self::SubscribePluginStoppedStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_plugin_stopped(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeSendPayFailureStream =
        Pin<Box<dyn Stream<Item = Result<SendPayFailureNotification, Status>> + Send + 'static>>;

    async fn subscribe_send_pay_failure(
        &self,
        request: Request<StreamSendPayFailureRequest>,
    ) -> Result<Response<Self::SubscribeSendPayFailureStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_send_pay_failure(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeSendPaySuccessStream =
        Pin<Box<dyn Stream<Item = Result<SendPaySuccessNotification, Status>> + Send + 'static>>;

    async fn subscribe_send_pay_success(
        &self,
        request: Request<StreamSendPaySuccessRequest>,
    ) -> Result<Response<Self::SubscribeSendPaySuccessStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_send_pay_success(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeShutdownStream =
        Pin<Box<dyn Stream<Item = Result<ShutdownNotification, Status>> + Send + 'static>>;

    async fn subscribe_shutdown(
        &self,
        request: Request<StreamShutdownRequest>,
    ) -> Result<Response<Self::SubscribeShutdownStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_shutdown(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribeWarningStream =
        Pin<Box<dyn Stream<Item = Result<WarningNotification, Status>> + Send + 'static>>;

    async fn subscribe_warning(
        &self,
        request: Request<StreamWarningRequest>,
    ) -> Result<Response<Self::SubscribeWarningStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_warning(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribePayPartEndStream =
        Pin<Box<dyn Stream<Item = Result<PayPartEndNotification, Status>> + Send + 'static>>;

    async fn subscribe_pay_part_end(
        &self,
        request: Request<StreamPayPartEndRequest>,
    ) -> Result<Response<Self::SubscribePayPartEndStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client.subscribe_pay_part_end(request.into_inner()).await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }

    type SubscribePayPartStartStream =
        Pin<Box<dyn Stream<Item = Result<PayPartStartNotification, Status>> + Send + 'static>>;

    async fn subscribe_pay_part_start(
        &self,
        request: Request<StreamPayPartStartRequest>,
    ) -> Result<Response<Self::SubscribePayPartStartStream>, Status> {
        let mut client = self.client_for(&request).await?;
        let response = client
            .subscribe_pay_part_start(request.into_inner())
            .await?;
        Ok(Response::new(Box::pin(response.into_inner())))
    }
}
