// Generated once from proto/cln/node.proto's `service Node` RPC list.
// Each method is a stub returning Unimplemented; real forwarding logic
// is filled in per-RPC as the Lightning proxy milestone implements it.
use std::pin::Pin;

use futures_core::Stream;
use proto::cln::node_server::Node;
use proto::cln::*;
use tonic::{Request, Response, Status};

#[derive(Default)]
pub struct NodeProxy;

#[tonic::async_trait]
impl Node for NodeProxy {
    async fn getinfo(
        &self,
        _request: Request<GetinfoRequest>,
    ) -> Result<Response<GetinfoResponse>, Status> {
        Err(Status::unimplemented("Getinfo not yet implemented"))
    }

    async fn list_peers(
        &self,
        _request: Request<ListpeersRequest>,
    ) -> Result<Response<ListpeersResponse>, Status> {
        Err(Status::unimplemented("ListPeers not yet implemented"))
    }

    async fn list_funds(
        &self,
        _request: Request<ListfundsRequest>,
    ) -> Result<Response<ListfundsResponse>, Status> {
        Err(Status::unimplemented("ListFunds not yet implemented"))
    }

    async fn send_pay(
        &self,
        _request: Request<SendpayRequest>,
    ) -> Result<Response<SendpayResponse>, Status> {
        Err(Status::unimplemented("SendPay not yet implemented"))
    }

    async fn list_channels(
        &self,
        _request: Request<ListchannelsRequest>,
    ) -> Result<Response<ListchannelsResponse>, Status> {
        Err(Status::unimplemented("ListChannels not yet implemented"))
    }

    async fn add_gossip(
        &self,
        _request: Request<AddgossipRequest>,
    ) -> Result<Response<AddgossipResponse>, Status> {
        Err(Status::unimplemented("AddGossip not yet implemented"))
    }

    async fn add_psbt_output(
        &self,
        _request: Request<AddpsbtoutputRequest>,
    ) -> Result<Response<AddpsbtoutputResponse>, Status> {
        Err(Status::unimplemented("AddPsbtOutput not yet implemented"))
    }

    async fn auto_clean_once(
        &self,
        _request: Request<AutocleanonceRequest>,
    ) -> Result<Response<AutocleanonceResponse>, Status> {
        Err(Status::unimplemented("AutoCleanOnce not yet implemented"))
    }

    async fn auto_clean_status(
        &self,
        _request: Request<AutocleanstatusRequest>,
    ) -> Result<Response<AutocleanstatusResponse>, Status> {
        Err(Status::unimplemented("AutoCleanStatus not yet implemented"))
    }

    async fn check_message(
        &self,
        _request: Request<CheckmessageRequest>,
    ) -> Result<Response<CheckmessageResponse>, Status> {
        Err(Status::unimplemented("CheckMessage not yet implemented"))
    }

    async fn close(
        &self,
        _request: Request<CloseRequest>,
    ) -> Result<Response<CloseResponse>, Status> {
        Err(Status::unimplemented("Close not yet implemented"))
    }

    async fn connect_peer(
        &self,
        _request: Request<ConnectRequest>,
    ) -> Result<Response<ConnectResponse>, Status> {
        Err(Status::unimplemented("ConnectPeer not yet implemented"))
    }

    async fn create_invoice(
        &self,
        _request: Request<CreateinvoiceRequest>,
    ) -> Result<Response<CreateinvoiceResponse>, Status> {
        Err(Status::unimplemented("CreateInvoice not yet implemented"))
    }

    async fn datastore(
        &self,
        _request: Request<DatastoreRequest>,
    ) -> Result<Response<DatastoreResponse>, Status> {
        Err(Status::unimplemented("Datastore not yet implemented"))
    }

    async fn datastore_usage(
        &self,
        _request: Request<DatastoreusageRequest>,
    ) -> Result<Response<DatastoreusageResponse>, Status> {
        Err(Status::unimplemented("DatastoreUsage not yet implemented"))
    }

    async fn create_onion(
        &self,
        _request: Request<CreateonionRequest>,
    ) -> Result<Response<CreateonionResponse>, Status> {
        Err(Status::unimplemented("CreateOnion not yet implemented"))
    }

    async fn del_datastore(
        &self,
        _request: Request<DeldatastoreRequest>,
    ) -> Result<Response<DeldatastoreResponse>, Status> {
        Err(Status::unimplemented("DelDatastore not yet implemented"))
    }

    async fn del_invoice(
        &self,
        _request: Request<DelinvoiceRequest>,
    ) -> Result<Response<DelinvoiceResponse>, Status> {
        Err(Status::unimplemented("DelInvoice not yet implemented"))
    }

    async fn dev_forget_channel(
        &self,
        _request: Request<DevforgetchannelRequest>,
    ) -> Result<Response<DevforgetchannelResponse>, Status> {
        Err(Status::unimplemented(
            "DevForgetChannel not yet implemented",
        ))
    }

    async fn emergency_recover(
        &self,
        _request: Request<EmergencyrecoverRequest>,
    ) -> Result<Response<EmergencyrecoverResponse>, Status> {
        Err(Status::unimplemented(
            "EmergencyRecover not yet implemented",
        ))
    }

    async fn get_emergency_recover_data(
        &self,
        _request: Request<GetemergencyrecoverdataRequest>,
    ) -> Result<Response<GetemergencyrecoverdataResponse>, Status> {
        Err(Status::unimplemented(
            "GetEmergencyRecoverData not yet implemented",
        ))
    }

    async fn expose_secret(
        &self,
        _request: Request<ExposesecretRequest>,
    ) -> Result<Response<ExposesecretResponse>, Status> {
        Err(Status::unimplemented("ExposeSecret not yet implemented"))
    }

    async fn recover(
        &self,
        _request: Request<RecoverRequest>,
    ) -> Result<Response<RecoverResponse>, Status> {
        Err(Status::unimplemented("Recover not yet implemented"))
    }

    async fn recover_channel(
        &self,
        _request: Request<RecoverchannelRequest>,
    ) -> Result<Response<RecoverchannelResponse>, Status> {
        Err(Status::unimplemented("RecoverChannel not yet implemented"))
    }

    async fn invoice(
        &self,
        _request: Request<InvoiceRequest>,
    ) -> Result<Response<InvoiceResponse>, Status> {
        Err(Status::unimplemented("Invoice not yet implemented"))
    }

    async fn create_invoice_request(
        &self,
        _request: Request<InvoicerequestRequest>,
    ) -> Result<Response<InvoicerequestResponse>, Status> {
        Err(Status::unimplemented(
            "CreateInvoiceRequest not yet implemented",
        ))
    }

    async fn disable_invoice_request(
        &self,
        _request: Request<DisableinvoicerequestRequest>,
    ) -> Result<Response<DisableinvoicerequestResponse>, Status> {
        Err(Status::unimplemented(
            "DisableInvoiceRequest not yet implemented",
        ))
    }

    async fn list_invoice_requests(
        &self,
        _request: Request<ListinvoicerequestsRequest>,
    ) -> Result<Response<ListinvoicerequestsResponse>, Status> {
        Err(Status::unimplemented(
            "ListInvoiceRequests not yet implemented",
        ))
    }

    async fn list_datastore(
        &self,
        _request: Request<ListdatastoreRequest>,
    ) -> Result<Response<ListdatastoreResponse>, Status> {
        Err(Status::unimplemented("ListDatastore not yet implemented"))
    }

    async fn list_invoices(
        &self,
        _request: Request<ListinvoicesRequest>,
    ) -> Result<Response<ListinvoicesResponse>, Status> {
        Err(Status::unimplemented("ListInvoices not yet implemented"))
    }

    async fn send_onion(
        &self,
        _request: Request<SendonionRequest>,
    ) -> Result<Response<SendonionResponse>, Status> {
        Err(Status::unimplemented("SendOnion not yet implemented"))
    }

    async fn list_send_pays(
        &self,
        _request: Request<ListsendpaysRequest>,
    ) -> Result<Response<ListsendpaysResponse>, Status> {
        Err(Status::unimplemented("ListSendPays not yet implemented"))
    }

    async fn list_transactions(
        &self,
        _request: Request<ListtransactionsRequest>,
    ) -> Result<Response<ListtransactionsResponse>, Status> {
        Err(Status::unimplemented(
            "ListTransactions not yet implemented",
        ))
    }

    async fn make_secret(
        &self,
        _request: Request<MakesecretRequest>,
    ) -> Result<Response<MakesecretResponse>, Status> {
        Err(Status::unimplemented("MakeSecret not yet implemented"))
    }

    async fn pay(&self, _request: Request<PayRequest>) -> Result<Response<PayResponse>, Status> {
        Err(Status::unimplemented("Pay not yet implemented"))
    }

    async fn list_nodes(
        &self,
        _request: Request<ListnodesRequest>,
    ) -> Result<Response<ListnodesResponse>, Status> {
        Err(Status::unimplemented("ListNodes not yet implemented"))
    }

    async fn wait_any_invoice(
        &self,
        _request: Request<WaitanyinvoiceRequest>,
    ) -> Result<Response<WaitanyinvoiceResponse>, Status> {
        Err(Status::unimplemented("WaitAnyInvoice not yet implemented"))
    }

    async fn wait_invoice(
        &self,
        _request: Request<WaitinvoiceRequest>,
    ) -> Result<Response<WaitinvoiceResponse>, Status> {
        Err(Status::unimplemented("WaitInvoice not yet implemented"))
    }

    async fn wait_send_pay(
        &self,
        _request: Request<WaitsendpayRequest>,
    ) -> Result<Response<WaitsendpayResponse>, Status> {
        Err(Status::unimplemented("WaitSendPay not yet implemented"))
    }

    async fn new_addr(
        &self,
        _request: Request<NewaddrRequest>,
    ) -> Result<Response<NewaddrResponse>, Status> {
        Err(Status::unimplemented("NewAddr not yet implemented"))
    }

    async fn withdraw(
        &self,
        _request: Request<WithdrawRequest>,
    ) -> Result<Response<WithdrawResponse>, Status> {
        Err(Status::unimplemented("Withdraw not yet implemented"))
    }

    async fn key_send(
        &self,
        _request: Request<KeysendRequest>,
    ) -> Result<Response<KeysendResponse>, Status> {
        Err(Status::unimplemented("KeySend not yet implemented"))
    }

    async fn fund_psbt(
        &self,
        _request: Request<FundpsbtRequest>,
    ) -> Result<Response<FundpsbtResponse>, Status> {
        Err(Status::unimplemented("FundPsbt not yet implemented"))
    }

    async fn send_psbt(
        &self,
        _request: Request<SendpsbtRequest>,
    ) -> Result<Response<SendpsbtResponse>, Status> {
        Err(Status::unimplemented("SendPsbt not yet implemented"))
    }

    async fn sign_psbt(
        &self,
        _request: Request<SignpsbtRequest>,
    ) -> Result<Response<SignpsbtResponse>, Status> {
        Err(Status::unimplemented("SignPsbt not yet implemented"))
    }

    async fn utxo_psbt(
        &self,
        _request: Request<UtxopsbtRequest>,
    ) -> Result<Response<UtxopsbtResponse>, Status> {
        Err(Status::unimplemented("UtxoPsbt not yet implemented"))
    }

    async fn tx_discard(
        &self,
        _request: Request<TxdiscardRequest>,
    ) -> Result<Response<TxdiscardResponse>, Status> {
        Err(Status::unimplemented("TxDiscard not yet implemented"))
    }

    async fn tx_prepare(
        &self,
        _request: Request<TxprepareRequest>,
    ) -> Result<Response<TxprepareResponse>, Status> {
        Err(Status::unimplemented("TxPrepare not yet implemented"))
    }

    async fn tx_send(
        &self,
        _request: Request<TxsendRequest>,
    ) -> Result<Response<TxsendResponse>, Status> {
        Err(Status::unimplemented("TxSend not yet implemented"))
    }

    async fn list_peer_channels(
        &self,
        _request: Request<ListpeerchannelsRequest>,
    ) -> Result<Response<ListpeerchannelsResponse>, Status> {
        Err(Status::unimplemented(
            "ListPeerChannels not yet implemented",
        ))
    }

    async fn list_closed_channels(
        &self,
        _request: Request<ListclosedchannelsRequest>,
    ) -> Result<Response<ListclosedchannelsResponse>, Status> {
        Err(Status::unimplemented(
            "ListClosedChannels not yet implemented",
        ))
    }

    async fn decode(
        &self,
        _request: Request<DecodeRequest>,
    ) -> Result<Response<DecodeResponse>, Status> {
        Err(Status::unimplemented("Decode not yet implemented"))
    }

    async fn del_pay(
        &self,
        _request: Request<DelpayRequest>,
    ) -> Result<Response<DelpayResponse>, Status> {
        Err(Status::unimplemented("DelPay not yet implemented"))
    }

    async fn del_forward(
        &self,
        _request: Request<DelforwardRequest>,
    ) -> Result<Response<DelforwardResponse>, Status> {
        Err(Status::unimplemented("DelForward not yet implemented"))
    }

    async fn disable_offer(
        &self,
        _request: Request<DisableofferRequest>,
    ) -> Result<Response<DisableofferResponse>, Status> {
        Err(Status::unimplemented("DisableOffer not yet implemented"))
    }

    async fn enable_offer(
        &self,
        _request: Request<EnableofferRequest>,
    ) -> Result<Response<EnableofferResponse>, Status> {
        Err(Status::unimplemented("EnableOffer not yet implemented"))
    }

    async fn disconnect(
        &self,
        _request: Request<DisconnectRequest>,
    ) -> Result<Response<DisconnectResponse>, Status> {
        Err(Status::unimplemented("Disconnect not yet implemented"))
    }

    async fn feerates(
        &self,
        _request: Request<FeeratesRequest>,
    ) -> Result<Response<FeeratesResponse>, Status> {
        Err(Status::unimplemented("Feerates not yet implemented"))
    }

    async fn fetch_bip353(
        &self,
        _request: Request<Fetchbip353Request>,
    ) -> Result<Response<Fetchbip353Response>, Status> {
        Err(Status::unimplemented("FetchBip353 not yet implemented"))
    }

    async fn fetch_invoice(
        &self,
        _request: Request<FetchinvoiceRequest>,
    ) -> Result<Response<FetchinvoiceResponse>, Status> {
        Err(Status::unimplemented("FetchInvoice not yet implemented"))
    }

    async fn cancel_recurring_invoice(
        &self,
        _request: Request<CancelrecurringinvoiceRequest>,
    ) -> Result<Response<CancelrecurringinvoiceResponse>, Status> {
        Err(Status::unimplemented(
            "CancelRecurringInvoice not yet implemented",
        ))
    }

    async fn fund_channel_cancel(
        &self,
        _request: Request<FundchannelCancelRequest>,
    ) -> Result<Response<FundchannelCancelResponse>, Status> {
        Err(Status::unimplemented(
            "FundChannelCancel not yet implemented",
        ))
    }

    async fn fund_channel_complete(
        &self,
        _request: Request<FundchannelCompleteRequest>,
    ) -> Result<Response<FundchannelCompleteResponse>, Status> {
        Err(Status::unimplemented(
            "FundChannelComplete not yet implemented",
        ))
    }

    async fn fund_channel(
        &self,
        _request: Request<FundchannelRequest>,
    ) -> Result<Response<FundchannelResponse>, Status> {
        Err(Status::unimplemented("FundChannel not yet implemented"))
    }

    async fn fund_channel_start(
        &self,
        _request: Request<FundchannelStartRequest>,
    ) -> Result<Response<FundchannelStartResponse>, Status> {
        Err(Status::unimplemented(
            "FundChannelStart not yet implemented",
        ))
    }

    async fn get_log(
        &self,
        _request: Request<GetlogRequest>,
    ) -> Result<Response<GetlogResponse>, Status> {
        Err(Status::unimplemented("GetLog not yet implemented"))
    }

    async fn funder_update(
        &self,
        _request: Request<FunderupdateRequest>,
    ) -> Result<Response<FunderupdateResponse>, Status> {
        Err(Status::unimplemented("FunderUpdate not yet implemented"))
    }

    async fn get_route(
        &self,
        _request: Request<GetrouteRequest>,
    ) -> Result<Response<GetrouteResponse>, Status> {
        Err(Status::unimplemented("GetRoute not yet implemented"))
    }

    async fn list_addresses(
        &self,
        _request: Request<ListaddressesRequest>,
    ) -> Result<Response<ListaddressesResponse>, Status> {
        Err(Status::unimplemented("ListAddresses not yet implemented"))
    }

    async fn list_forwards(
        &self,
        _request: Request<ListforwardsRequest>,
    ) -> Result<Response<ListforwardsResponse>, Status> {
        Err(Status::unimplemented("ListForwards not yet implemented"))
    }

    async fn list_offers(
        &self,
        _request: Request<ListoffersRequest>,
    ) -> Result<Response<ListoffersResponse>, Status> {
        Err(Status::unimplemented("ListOffers not yet implemented"))
    }

    async fn list_pays(
        &self,
        _request: Request<ListpaysRequest>,
    ) -> Result<Response<ListpaysResponse>, Status> {
        Err(Status::unimplemented("ListPays not yet implemented"))
    }

    async fn list_htlcs(
        &self,
        _request: Request<ListhtlcsRequest>,
    ) -> Result<Response<ListhtlcsResponse>, Status> {
        Err(Status::unimplemented("ListHtlcs not yet implemented"))
    }

    async fn multi_fund_channel(
        &self,
        _request: Request<MultifundchannelRequest>,
    ) -> Result<Response<MultifundchannelResponse>, Status> {
        Err(Status::unimplemented(
            "MultiFundChannel not yet implemented",
        ))
    }

    async fn multi_withdraw(
        &self,
        _request: Request<MultiwithdrawRequest>,
    ) -> Result<Response<MultiwithdrawResponse>, Status> {
        Err(Status::unimplemented("MultiWithdraw not yet implemented"))
    }

    async fn offer(
        &self,
        _request: Request<OfferRequest>,
    ) -> Result<Response<OfferResponse>, Status> {
        Err(Status::unimplemented("Offer not yet implemented"))
    }

    async fn open_channel_abort(
        &self,
        _request: Request<OpenchannelAbortRequest>,
    ) -> Result<Response<OpenchannelAbortResponse>, Status> {
        Err(Status::unimplemented(
            "OpenChannelAbort not yet implemented",
        ))
    }

    async fn open_channel_bump(
        &self,
        _request: Request<OpenchannelBumpRequest>,
    ) -> Result<Response<OpenchannelBumpResponse>, Status> {
        Err(Status::unimplemented("OpenChannelBump not yet implemented"))
    }

    async fn open_channel_init(
        &self,
        _request: Request<OpenchannelInitRequest>,
    ) -> Result<Response<OpenchannelInitResponse>, Status> {
        Err(Status::unimplemented("OpenChannelInit not yet implemented"))
    }

    async fn open_channel_signed(
        &self,
        _request: Request<OpenchannelSignedRequest>,
    ) -> Result<Response<OpenchannelSignedResponse>, Status> {
        Err(Status::unimplemented(
            "OpenChannelSigned not yet implemented",
        ))
    }

    async fn open_channel_update(
        &self,
        _request: Request<OpenchannelUpdateRequest>,
    ) -> Result<Response<OpenchannelUpdateResponse>, Status> {
        Err(Status::unimplemented(
            "OpenChannelUpdate not yet implemented",
        ))
    }

    async fn ping(&self, _request: Request<PingRequest>) -> Result<Response<PingResponse>, Status> {
        Err(Status::unimplemented("Ping not yet implemented"))
    }

    async fn plugin(
        &self,
        _request: Request<PluginRequest>,
    ) -> Result<Response<PluginResponse>, Status> {
        Err(Status::unimplemented("Plugin not yet implemented"))
    }

    async fn rene_pay_status(
        &self,
        _request: Request<RenepaystatusRequest>,
    ) -> Result<Response<RenepaystatusResponse>, Status> {
        Err(Status::unimplemented("RenePayStatus not yet implemented"))
    }

    async fn rene_pay(
        &self,
        _request: Request<RenepayRequest>,
    ) -> Result<Response<RenepayResponse>, Status> {
        Err(Status::unimplemented("RenePay not yet implemented"))
    }

    async fn reserve_inputs(
        &self,
        _request: Request<ReserveinputsRequest>,
    ) -> Result<Response<ReserveinputsResponse>, Status> {
        Err(Status::unimplemented("ReserveInputs not yet implemented"))
    }

    async fn send_custom_msg(
        &self,
        _request: Request<SendcustommsgRequest>,
    ) -> Result<Response<SendcustommsgResponse>, Status> {
        Err(Status::unimplemented("SendCustomMsg not yet implemented"))
    }

    async fn send_invoice(
        &self,
        _request: Request<SendinvoiceRequest>,
    ) -> Result<Response<SendinvoiceResponse>, Status> {
        Err(Status::unimplemented("SendInvoice not yet implemented"))
    }

    async fn set_channel(
        &self,
        _request: Request<SetchannelRequest>,
    ) -> Result<Response<SetchannelResponse>, Status> {
        Err(Status::unimplemented("SetChannel not yet implemented"))
    }

    async fn set_config(
        &self,
        _request: Request<SetconfigRequest>,
    ) -> Result<Response<SetconfigResponse>, Status> {
        Err(Status::unimplemented("SetConfig not yet implemented"))
    }

    async fn set_psbt_version(
        &self,
        _request: Request<SetpsbtversionRequest>,
    ) -> Result<Response<SetpsbtversionResponse>, Status> {
        Err(Status::unimplemented("SetPsbtVersion not yet implemented"))
    }

    async fn sign_invoice(
        &self,
        _request: Request<SigninvoiceRequest>,
    ) -> Result<Response<SigninvoiceResponse>, Status> {
        Err(Status::unimplemented("SignInvoice not yet implemented"))
    }

    async fn sign_message(
        &self,
        _request: Request<SignmessageRequest>,
    ) -> Result<Response<SignmessageResponse>, Status> {
        Err(Status::unimplemented("SignMessage not yet implemented"))
    }

    async fn splice_init(
        &self,
        _request: Request<SpliceInitRequest>,
    ) -> Result<Response<SpliceInitResponse>, Status> {
        Err(Status::unimplemented("SpliceInit not yet implemented"))
    }

    async fn splice_signed(
        &self,
        _request: Request<SpliceSignedRequest>,
    ) -> Result<Response<SpliceSignedResponse>, Status> {
        Err(Status::unimplemented("SpliceSigned not yet implemented"))
    }

    async fn splice_update(
        &self,
        _request: Request<SpliceUpdateRequest>,
    ) -> Result<Response<SpliceUpdateResponse>, Status> {
        Err(Status::unimplemented("SpliceUpdate not yet implemented"))
    }

    async fn splice_in(
        &self,
        _request: Request<SpliceinRequest>,
    ) -> Result<Response<SpliceinResponse>, Status> {
        Err(Status::unimplemented("SpliceIn not yet implemented"))
    }

    async fn splice_out(
        &self,
        _request: Request<SpliceoutRequest>,
    ) -> Result<Response<SpliceoutResponse>, Status> {
        Err(Status::unimplemented("SpliceOut not yet implemented"))
    }

    async fn dev_splice(
        &self,
        _request: Request<DevspliceRequest>,
    ) -> Result<Response<DevspliceResponse>, Status> {
        Err(Status::unimplemented("DevSplice not yet implemented"))
    }

    async fn unreserve_inputs(
        &self,
        _request: Request<UnreserveinputsRequest>,
    ) -> Result<Response<UnreserveinputsResponse>, Status> {
        Err(Status::unimplemented("UnreserveInputs not yet implemented"))
    }

    async fn upgrade_wallet(
        &self,
        _request: Request<UpgradewalletRequest>,
    ) -> Result<Response<UpgradewalletResponse>, Status> {
        Err(Status::unimplemented("UpgradeWallet not yet implemented"))
    }

    async fn wait_block_height(
        &self,
        _request: Request<WaitblockheightRequest>,
    ) -> Result<Response<WaitblockheightResponse>, Status> {
        Err(Status::unimplemented("WaitBlockHeight not yet implemented"))
    }

    async fn wait(&self, _request: Request<WaitRequest>) -> Result<Response<WaitResponse>, Status> {
        Err(Status::unimplemented("Wait not yet implemented"))
    }

    async fn list_configs(
        &self,
        _request: Request<ListconfigsRequest>,
    ) -> Result<Response<ListconfigsResponse>, Status> {
        Err(Status::unimplemented("ListConfigs not yet implemented"))
    }

    async fn stop(&self, _request: Request<StopRequest>) -> Result<Response<StopResponse>, Status> {
        Err(Status::unimplemented("Stop not yet implemented"))
    }

    async fn help(&self, _request: Request<HelpRequest>) -> Result<Response<HelpResponse>, Status> {
        Err(Status::unimplemented("Help not yet implemented"))
    }

    async fn pre_approve_keysend(
        &self,
        _request: Request<PreapprovekeysendRequest>,
    ) -> Result<Response<PreapprovekeysendResponse>, Status> {
        Err(Status::unimplemented(
            "PreApproveKeysend not yet implemented",
        ))
    }

    async fn pre_approve_invoice(
        &self,
        _request: Request<PreapproveinvoiceRequest>,
    ) -> Result<Response<PreapproveinvoiceResponse>, Status> {
        Err(Status::unimplemented(
            "PreApproveInvoice not yet implemented",
        ))
    }

    async fn static_backup(
        &self,
        _request: Request<StaticbackupRequest>,
    ) -> Result<Response<StaticbackupResponse>, Status> {
        Err(Status::unimplemented("StaticBackup not yet implemented"))
    }

    async fn bkpr_channels_apy(
        &self,
        _request: Request<BkprchannelsapyRequest>,
    ) -> Result<Response<BkprchannelsapyResponse>, Status> {
        Err(Status::unimplemented("BkprChannelsApy not yet implemented"))
    }

    async fn bkpr_dump_income_csv(
        &self,
        _request: Request<BkprdumpincomecsvRequest>,
    ) -> Result<Response<BkprdumpincomecsvResponse>, Status> {
        Err(Status::unimplemented(
            "BkprDumpIncomeCsv not yet implemented",
        ))
    }

    async fn bkpr_inspect(
        &self,
        _request: Request<BkprinspectRequest>,
    ) -> Result<Response<BkprinspectResponse>, Status> {
        Err(Status::unimplemented("BkprInspect not yet implemented"))
    }

    async fn bkpr_list_account_events(
        &self,
        _request: Request<BkprlistaccounteventsRequest>,
    ) -> Result<Response<BkprlistaccounteventsResponse>, Status> {
        Err(Status::unimplemented(
            "BkprListAccountEvents not yet implemented",
        ))
    }

    async fn bkpr_list_balances(
        &self,
        _request: Request<BkprlistbalancesRequest>,
    ) -> Result<Response<BkprlistbalancesResponse>, Status> {
        Err(Status::unimplemented(
            "BkprListBalances not yet implemented",
        ))
    }

    async fn bkpr_list_income(
        &self,
        _request: Request<BkprlistincomeRequest>,
    ) -> Result<Response<BkprlistincomeResponse>, Status> {
        Err(Status::unimplemented("BkprListIncome not yet implemented"))
    }

    async fn bkpr_edit_description_by_payment_id(
        &self,
        _request: Request<BkpreditdescriptionbypaymentidRequest>,
    ) -> Result<Response<BkpreditdescriptionbypaymentidResponse>, Status> {
        Err(Status::unimplemented(
            "BkprEditDescriptionByPaymentId not yet implemented",
        ))
    }

    async fn bkpr_edit_description_by_outpoint(
        &self,
        _request: Request<BkpreditdescriptionbyoutpointRequest>,
    ) -> Result<Response<BkpreditdescriptionbyoutpointResponse>, Status> {
        Err(Status::unimplemented(
            "BkprEditDescriptionByOutpoint not yet implemented",
        ))
    }

    async fn bkpr_report(
        &self,
        _request: Request<BkprreportRequest>,
    ) -> Result<Response<BkprreportResponse>, Status> {
        Err(Status::unimplemented("BkprReport not yet implemented"))
    }

    async fn blacklist_rune(
        &self,
        _request: Request<BlacklistruneRequest>,
    ) -> Result<Response<BlacklistruneResponse>, Status> {
        Err(Status::unimplemented("BlacklistRune not yet implemented"))
    }

    async fn check_rune(
        &self,
        _request: Request<CheckruneRequest>,
    ) -> Result<Response<CheckruneResponse>, Status> {
        Err(Status::unimplemented("CheckRune not yet implemented"))
    }

    async fn create_rune(
        &self,
        _request: Request<CreateruneRequest>,
    ) -> Result<Response<CreateruneResponse>, Status> {
        Err(Status::unimplemented("CreateRune not yet implemented"))
    }

    async fn show_runes(
        &self,
        _request: Request<ShowrunesRequest>,
    ) -> Result<Response<ShowrunesResponse>, Status> {
        Err(Status::unimplemented("ShowRunes not yet implemented"))
    }

    async fn ask_rene_unreserve(
        &self,
        _request: Request<AskreneunreserveRequest>,
    ) -> Result<Response<AskreneunreserveResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneUnreserve not yet implemented",
        ))
    }

    async fn ask_rene_list_layers(
        &self,
        _request: Request<AskrenelistlayersRequest>,
    ) -> Result<Response<AskrenelistlayersResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneListLayers not yet implemented",
        ))
    }

    async fn ask_rene_create_layer(
        &self,
        _request: Request<AskrenecreatelayerRequest>,
    ) -> Result<Response<AskrenecreatelayerResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneCreateLayer not yet implemented",
        ))
    }

    async fn ask_rene_remove_layer(
        &self,
        _request: Request<AskreneremovelayerRequest>,
    ) -> Result<Response<AskreneremovelayerResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneRemoveLayer not yet implemented",
        ))
    }

    async fn ask_rene_remove_channel_update(
        &self,
        _request: Request<AskreneremovechannelupdateRequest>,
    ) -> Result<Response<AskreneremovechannelupdateResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneRemoveChannelUpdate not yet implemented",
        ))
    }

    async fn ask_rene_reserve(
        &self,
        _request: Request<AskrenereserveRequest>,
    ) -> Result<Response<AskrenereserveResponse>, Status> {
        Err(Status::unimplemented("AskReneReserve not yet implemented"))
    }

    async fn ask_rene_age(
        &self,
        _request: Request<AskreneageRequest>,
    ) -> Result<Response<AskreneageResponse>, Status> {
        Err(Status::unimplemented("AskReneAge not yet implemented"))
    }

    async fn get_routes(
        &self,
        _request: Request<GetroutesRequest>,
    ) -> Result<Response<GetroutesResponse>, Status> {
        Err(Status::unimplemented("GetRoutes not yet implemented"))
    }

    async fn ask_rene_disable_node(
        &self,
        _request: Request<AskrenedisablenodeRequest>,
    ) -> Result<Response<AskrenedisablenodeResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneDisableNode not yet implemented",
        ))
    }

    async fn ask_rene_inform_channel(
        &self,
        _request: Request<AskreneinformchannelRequest>,
    ) -> Result<Response<AskreneinformchannelResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneInformChannel not yet implemented",
        ))
    }

    async fn ask_rene_create_channel(
        &self,
        _request: Request<AskrenecreatechannelRequest>,
    ) -> Result<Response<AskrenecreatechannelResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneCreateChannel not yet implemented",
        ))
    }

    async fn ask_rene_update_channel(
        &self,
        _request: Request<AskreneupdatechannelRequest>,
    ) -> Result<Response<AskreneupdatechannelResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneUpdateChannel not yet implemented",
        ))
    }

    async fn ask_rene_bias_channel(
        &self,
        _request: Request<AskrenebiaschannelRequest>,
    ) -> Result<Response<AskrenebiaschannelResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneBiasChannel not yet implemented",
        ))
    }

    async fn askrene_bias_node(
        &self,
        _request: Request<AskrenebiasnodeRequest>,
    ) -> Result<Response<AskrenebiasnodeResponse>, Status> {
        Err(Status::unimplemented("AskreneBiasNode not yet implemented"))
    }

    async fn ask_rene_list_reservations(
        &self,
        _request: Request<AskrenelistreservationsRequest>,
    ) -> Result<Response<AskrenelistreservationsResponse>, Status> {
        Err(Status::unimplemented(
            "AskReneListReservations not yet implemented",
        ))
    }

    async fn inject_payment_onion(
        &self,
        _request: Request<InjectpaymentonionRequest>,
    ) -> Result<Response<InjectpaymentonionResponse>, Status> {
        Err(Status::unimplemented(
            "InjectPaymentOnion not yet implemented",
        ))
    }

    async fn inject_onion_message(
        &self,
        _request: Request<InjectonionmessageRequest>,
    ) -> Result<Response<InjectonionmessageResponse>, Status> {
        Err(Status::unimplemented(
            "InjectOnionMessage not yet implemented",
        ))
    }

    async fn xpay(&self, _request: Request<XpayRequest>) -> Result<Response<XpayResponse>, Status> {
        Err(Status::unimplemented("Xpay not yet implemented"))
    }

    async fn sign_message_with_key(
        &self,
        _request: Request<SignmessagewithkeyRequest>,
    ) -> Result<Response<SignmessagewithkeyResponse>, Status> {
        Err(Status::unimplemented(
            "SignMessageWithKey not yet implemented",
        ))
    }

    async fn list_channel_moves(
        &self,
        _request: Request<ListchannelmovesRequest>,
    ) -> Result<Response<ListchannelmovesResponse>, Status> {
        Err(Status::unimplemented(
            "ListChannelMoves not yet implemented",
        ))
    }

    async fn list_chain_moves(
        &self,
        _request: Request<ListchainmovesRequest>,
    ) -> Result<Response<ListchainmovesResponse>, Status> {
        Err(Status::unimplemented("ListChainMoves not yet implemented"))
    }

    async fn list_network_events(
        &self,
        _request: Request<ListnetworkeventsRequest>,
    ) -> Result<Response<ListnetworkeventsResponse>, Status> {
        Err(Status::unimplemented(
            "ListNetworkEvents not yet implemented",
        ))
    }

    async fn del_network_event(
        &self,
        _request: Request<DelnetworkeventRequest>,
    ) -> Result<Response<DelnetworkeventResponse>, Status> {
        Err(Status::unimplemented("DelNetworkEvent not yet implemented"))
    }

    async fn clnrest_register_path(
        &self,
        _request: Request<ClnrestregisterpathRequest>,
    ) -> Result<Response<ClnrestregisterpathResponse>, Status> {
        Err(Status::unimplemented(
            "ClnrestRegisterPath not yet implemented",
        ))
    }

    async fn list_currency_rates(
        &self,
        _request: Request<ListcurrencyratesRequest>,
    ) -> Result<Response<ListcurrencyratesResponse>, Status> {
        Err(Status::unimplemented(
            "ListCurrencyRates not yet implemented",
        ))
    }

    async fn currency_convert(
        &self,
        _request: Request<CurrencyconvertRequest>,
    ) -> Result<Response<CurrencyconvertResponse>, Status> {
        Err(Status::unimplemented("CurrencyConvert not yet implemented"))
    }

    async fn currency_rate(
        &self,
        _request: Request<CurrencyrateRequest>,
    ) -> Result<Response<CurrencyrateResponse>, Status> {
        Err(Status::unimplemented("CurrencyRate not yet implemented"))
    }

    async fn send_amount(
        &self,
        _request: Request<SendamountRequest>,
    ) -> Result<Response<SendamountResponse>, Status> {
        Err(Status::unimplemented("SendAmount not yet implemented"))
    }

    async fn create_proof(
        &self,
        _request: Request<CreateproofRequest>,
    ) -> Result<Response<CreateproofResponse>, Status> {
        Err(Status::unimplemented("CreateProof not yet implemented"))
    }

    async fn xkeysend(
        &self,
        _request: Request<XkeysendRequest>,
    ) -> Result<Response<XkeysendResponse>, Status> {
        Err(Status::unimplemented("Xkeysend not yet implemented"))
    }

    async fn graceful(
        &self,
        _request: Request<GracefulRequest>,
    ) -> Result<Response<GracefulResponse>, Status> {
        Err(Status::unimplemented("Graceful not yet implemented"))
    }

    type SubscribeBalanceSnapshotStream =
        Pin<Box<dyn Stream<Item = Result<BalanceSnapshotNotification, Status>> + Send + 'static>>;

    async fn subscribe_balance_snapshot(
        &self,
        _request: Request<StreamBalanceSnapshotRequest>,
    ) -> Result<Response<Self::SubscribeBalanceSnapshotStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeBalanceSnapshot not yet implemented",
        ))
    }

    type SubscribeBlockAddedStream =
        Pin<Box<dyn Stream<Item = Result<BlockAddedNotification, Status>> + Send + 'static>>;

    async fn subscribe_block_added(
        &self,
        _request: Request<StreamBlockAddedRequest>,
    ) -> Result<Response<Self::SubscribeBlockAddedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeBlockAdded not yet implemented",
        ))
    }

    type SubscribeChannelOpenFailedStream =
        Pin<Box<dyn Stream<Item = Result<ChannelOpenFailedNotification, Status>> + Send + 'static>>;

    async fn subscribe_channel_open_failed(
        &self,
        _request: Request<StreamChannelOpenFailedRequest>,
    ) -> Result<Response<Self::SubscribeChannelOpenFailedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeChannelOpenFailed not yet implemented",
        ))
    }

    type SubscribeChannelOpenedStream =
        Pin<Box<dyn Stream<Item = Result<ChannelOpenedNotification, Status>> + Send + 'static>>;

    async fn subscribe_channel_opened(
        &self,
        _request: Request<StreamChannelOpenedRequest>,
    ) -> Result<Response<Self::SubscribeChannelOpenedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeChannelOpened not yet implemented",
        ))
    }

    type SubscribeChannelStateChangedStream = Pin<
        Box<dyn Stream<Item = Result<ChannelStateChangedNotification, Status>> + Send + 'static>,
    >;

    async fn subscribe_channel_state_changed(
        &self,
        _request: Request<StreamChannelStateChangedRequest>,
    ) -> Result<Response<Self::SubscribeChannelStateChangedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeChannelStateChanged not yet implemented",
        ))
    }

    type SubscribeConnectStream =
        Pin<Box<dyn Stream<Item = Result<PeerConnectNotification, Status>> + Send + 'static>>;

    async fn subscribe_connect(
        &self,
        _request: Request<StreamConnectRequest>,
    ) -> Result<Response<Self::SubscribeConnectStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeConnect not yet implemented",
        ))
    }

    type SubscribeCoinMovementStream =
        Pin<Box<dyn Stream<Item = Result<CoinMovementNotification, Status>> + Send + 'static>>;

    async fn subscribe_coin_movement(
        &self,
        _request: Request<StreamCoinMovementRequest>,
    ) -> Result<Response<Self::SubscribeCoinMovementStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeCoinMovement not yet implemented",
        ))
    }

    type SubscribeCustomMsgStream =
        Pin<Box<dyn Stream<Item = Result<CustomMsgNotification, Status>> + Send + 'static>>;

    async fn subscribe_custom_msg(
        &self,
        _request: Request<StreamCustomMsgRequest>,
    ) -> Result<Response<Self::SubscribeCustomMsgStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeCustomMsg not yet implemented",
        ))
    }

    type SubscribeDeprecatedOneshotStream =
        Pin<Box<dyn Stream<Item = Result<DeprecatedOneshotNotification, Status>> + Send + 'static>>;

    async fn subscribe_deprecated_oneshot(
        &self,
        _request: Request<StreamDeprecatedOneshotRequest>,
    ) -> Result<Response<Self::SubscribeDeprecatedOneshotStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeDeprecatedOneshot not yet implemented",
        ))
    }

    type SubscribeDisconnectStream =
        Pin<Box<dyn Stream<Item = Result<DisconnectNotification, Status>> + Send + 'static>>;

    async fn subscribe_disconnect(
        &self,
        _request: Request<StreamDisconnectRequest>,
    ) -> Result<Response<Self::SubscribeDisconnectStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeDisconnect not yet implemented",
        ))
    }

    type SubscribeForwardEventStream =
        Pin<Box<dyn Stream<Item = Result<ForwardEventNotification, Status>> + Send + 'static>>;

    async fn subscribe_forward_event(
        &self,
        _request: Request<StreamForwardEventRequest>,
    ) -> Result<Response<Self::SubscribeForwardEventStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeForwardEvent not yet implemented",
        ))
    }

    type SubscribeInvoiceCreationStream =
        Pin<Box<dyn Stream<Item = Result<InvoiceCreationNotification, Status>> + Send + 'static>>;

    async fn subscribe_invoice_creation(
        &self,
        _request: Request<StreamInvoiceCreationRequest>,
    ) -> Result<Response<Self::SubscribeInvoiceCreationStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeInvoiceCreation not yet implemented",
        ))
    }

    type SubscribeInvoicePaymentStream =
        Pin<Box<dyn Stream<Item = Result<InvoicePaymentNotification, Status>> + Send + 'static>>;

    async fn subscribe_invoice_payment(
        &self,
        _request: Request<StreamInvoicePaymentRequest>,
    ) -> Result<Response<Self::SubscribeInvoicePaymentStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeInvoicePayment not yet implemented",
        ))
    }

    type SubscribeLogStream =
        Pin<Box<dyn Stream<Item = Result<LogNotification, Status>> + Send + 'static>>;

    async fn subscribe_log(
        &self,
        _request: Request<StreamLogRequest>,
    ) -> Result<Response<Self::SubscribeLogStream>, Status> {
        Err(Status::unimplemented("SubscribeLog not yet implemented"))
    }

    type SubscribeOnionMessageForwardFailStream = Pin<
        Box<
            dyn Stream<Item = Result<OnionMessageForwardFailNotification, Status>> + Send + 'static,
        >,
    >;

    async fn subscribe_onion_message_forward_fail(
        &self,
        _request: Request<StreamOnionMessageForwardFailRequest>,
    ) -> Result<Response<Self::SubscribeOnionMessageForwardFailStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeOnionMessageForwardFail not yet implemented",
        ))
    }

    type SubscribeOpenChannelPeerSigsStream = Pin<
        Box<dyn Stream<Item = Result<OpenChannelPeerSigsNotification, Status>> + Send + 'static>,
    >;

    async fn subscribe_open_channel_peer_sigs(
        &self,
        _request: Request<StreamOpenChannelPeerSigsRequest>,
    ) -> Result<Response<Self::SubscribeOpenChannelPeerSigsStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeOpenChannelPeerSigs not yet implemented",
        ))
    }

    type SubscribePluginStartedStream =
        Pin<Box<dyn Stream<Item = Result<PluginStartedNotification, Status>> + Send + 'static>>;

    async fn subscribe_plugin_started(
        &self,
        _request: Request<StreamPluginStartedRequest>,
    ) -> Result<Response<Self::SubscribePluginStartedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribePluginStarted not yet implemented",
        ))
    }

    type SubscribePluginStoppedStream =
        Pin<Box<dyn Stream<Item = Result<PluginStoppedNotification, Status>> + Send + 'static>>;

    async fn subscribe_plugin_stopped(
        &self,
        _request: Request<StreamPluginStoppedRequest>,
    ) -> Result<Response<Self::SubscribePluginStoppedStream>, Status> {
        Err(Status::unimplemented(
            "SubscribePluginStopped not yet implemented",
        ))
    }

    type SubscribeSendPayFailureStream =
        Pin<Box<dyn Stream<Item = Result<SendPayFailureNotification, Status>> + Send + 'static>>;

    async fn subscribe_send_pay_failure(
        &self,
        _request: Request<StreamSendPayFailureRequest>,
    ) -> Result<Response<Self::SubscribeSendPayFailureStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeSendPayFailure not yet implemented",
        ))
    }

    type SubscribeSendPaySuccessStream =
        Pin<Box<dyn Stream<Item = Result<SendPaySuccessNotification, Status>> + Send + 'static>>;

    async fn subscribe_send_pay_success(
        &self,
        _request: Request<StreamSendPaySuccessRequest>,
    ) -> Result<Response<Self::SubscribeSendPaySuccessStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeSendPaySuccess not yet implemented",
        ))
    }

    type SubscribeShutdownStream =
        Pin<Box<dyn Stream<Item = Result<ShutdownNotification, Status>> + Send + 'static>>;

    async fn subscribe_shutdown(
        &self,
        _request: Request<StreamShutdownRequest>,
    ) -> Result<Response<Self::SubscribeShutdownStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeShutdown not yet implemented",
        ))
    }

    type SubscribeWarningStream =
        Pin<Box<dyn Stream<Item = Result<WarningNotification, Status>> + Send + 'static>>;

    async fn subscribe_warning(
        &self,
        _request: Request<StreamWarningRequest>,
    ) -> Result<Response<Self::SubscribeWarningStream>, Status> {
        Err(Status::unimplemented(
            "SubscribeWarning not yet implemented",
        ))
    }

    type SubscribePayPartEndStream =
        Pin<Box<dyn Stream<Item = Result<PayPartEndNotification, Status>> + Send + 'static>>;

    async fn subscribe_pay_part_end(
        &self,
        _request: Request<StreamPayPartEndRequest>,
    ) -> Result<Response<Self::SubscribePayPartEndStream>, Status> {
        Err(Status::unimplemented(
            "SubscribePayPartEnd not yet implemented",
        ))
    }

    type SubscribePayPartStartStream =
        Pin<Box<dyn Stream<Item = Result<PayPartStartNotification, Status>> + Send + 'static>>;

    async fn subscribe_pay_part_start(
        &self,
        _request: Request<StreamPayPartStartRequest>,
    ) -> Result<Response<Self::SubscribePayPartStartStream>, Status> {
        Err(Status::unimplemented(
            "SubscribePayPartStart not yet implemented",
        ))
    }
}
