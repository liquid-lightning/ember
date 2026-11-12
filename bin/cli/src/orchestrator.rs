use proto::ember::orchestrator::v1::orchestrator_client::OrchestratorClient;
use proto::ember::orchestrator::v1::{
    ChallengeRequest, DeleteNodeRequest, ListNodesRequest, NodeInfoRequest, RecoveryRequest,
    RegistrationRequest,
};
use tonic::transport::Channel;
use tonic::Request;

use crate::client::{authed, CliError};

pub async fn get_challenge(channel: Channel) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = Request::new(ChallengeRequest {});
    println!("{:#?}", client.get_challenge(request).await?.into_inner());
    Ok(())
}

pub async fn register(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = authed(
        RegistrationRequest {
            network: String::new(),
            challenge: Vec::new(),
            signature: Vec::new(),
            csr: Vec::new(),
            invite_code: String::new(),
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
    let mut client = OrchestratorClient::new(channel);
    let request = authed(
        RecoveryRequest {
            mnemonic,
            challenge: Vec::new(),
            signature: Vec::new(),
            csr: Vec::new(),
        },
        user_id,
    )?;
    println!("{:#?}", client.recover(request).await?.into_inner());
    Ok(())
}

pub async fn node_info(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = Request::new(NodeInfoRequest { node_id });
    println!("{:#?}", client.get_node_info(request).await?.into_inner());
    Ok(())
}

pub async fn list_nodes(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = authed(ListNodesRequest {}, user_id)?;
    println!("{:#?}", client.list_nodes(request).await?.into_inner());
    Ok(())
}

pub async fn delete_node(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = Request::new(DeleteNodeRequest { node_id });
    client.delete_node(request).await?;
    println!("deleted");
    Ok(())
}
