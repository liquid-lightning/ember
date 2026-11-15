use proto::ember::scheduler::v1::scheduler_client::SchedulerClient;
use proto::ember::scheduler::v1::{
    ChallengeRequest, DeleteNodeRequest, ListNodesRequest, NodeInfoRequest, RecoveryRequest,
    RegistrationRequest,
};
use tonic::transport::Channel;
use tonic::Request;

use crate::client::{authed, CliError};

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
