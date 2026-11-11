use clap::{Parser, Subcommand};
use proto::cln::node_client::NodeClient;
use proto::cln::{GetinfoRequest, ListfundsRequest, ListpeersRequest};
use proto::ember::orchestrator::v1::orchestrator_client::OrchestratorClient;
use proto::ember::orchestrator::v1::{
    DeleteNodeRequest, GetNodeStatusRequest, ListNodesRequest, RecoverNodeRequest,
    RegisterNodeRequest,
};
use tonic::metadata::MetadataValue;
use tonic::transport::Channel;
use tonic::Request;

/// CLI for ember-server: node lifecycle (Orchestrator) plus a few common CLN
/// calls proxied straight through to the caller's node. Not a full CLN
/// client - see proto/cln/node.proto for everything else `Node` exposes.
#[derive(Parser)]
#[command(name = "ember-cli")]
struct Cli {
    /// ember-server gRPC address
    #[arg(long, global = true, env = "EMBER_CLI_ADDR", default_value = "http://localhost:50051")]
    addr: String,

    /// Caller identity sent as the x-user-id metadata header. Required by
    /// register-node, recover-node, list-nodes, and the cln-* commands;
    /// node-status and delete-node don't check it (see bin/server/src/auth.rs).
    #[arg(long, global = true, env = "EMBER_CLI_USER_ID")]
    user_id: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Register a new node, returning its id and recovery mnemonic
    RegisterNode,
    /// Recover a previously registered node from its mnemonic
    RecoverNode { mnemonic: String },
    /// Get a node's current status
    NodeStatus { node_id: String },
    /// List nodes registered to the caller
    ListNodes,
    /// Delete a node
    DeleteNode { node_id: String },
    /// CLN Getinfo, proxied to the caller's node
    ClnGetinfo,
    /// CLN ListFunds, proxied to the caller's node
    ClnListFunds {
        /// Only include spent outputs (omit for all)
        #[arg(long)]
        spent: Option<bool>,
    },
    /// CLN ListPeers, proxied to the caller's node
    ClnListPeers,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli).await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if requires_user_id(&cli.command) && cli.user_id.is_none() {
        return Err("this command requires --user-id (or EMBER_CLI_USER_ID)".into());
    }

    let channel = Channel::from_shared(cli.addr)?.connect().await?;

    match cli.command {
        Command::RegisterNode => {
            let mut client = OrchestratorClient::new(channel);
            let request = authed(RegisterNodeRequest {}, &cli.user_id)?;
            println!("{:#?}", client.register_node(request).await?.into_inner());
        }
        Command::RecoverNode { mnemonic } => {
            let mut client = OrchestratorClient::new(channel);
            let request = authed(RecoverNodeRequest { mnemonic }, &cli.user_id)?;
            println!("{:#?}", client.recover_node(request).await?.into_inner());
        }
        Command::NodeStatus { node_id } => {
            let mut client = OrchestratorClient::new(channel);
            let request = Request::new(GetNodeStatusRequest { node_id });
            println!(
                "{:#?}",
                client.get_node_status(request).await?.into_inner()
            );
        }
        Command::ListNodes => {
            let mut client = OrchestratorClient::new(channel);
            let request = authed(ListNodesRequest {}, &cli.user_id)?;
            println!("{:#?}", client.list_nodes(request).await?.into_inner());
        }
        Command::DeleteNode { node_id } => {
            let mut client = OrchestratorClient::new(channel);
            let request = Request::new(DeleteNodeRequest { node_id });
            client.delete_node(request).await?;
            println!("deleted");
        }
        Command::ClnGetinfo => {
            let mut client = NodeClient::new(channel);
            let request = authed(GetinfoRequest {}, &cli.user_id)?;
            println!("{:#?}", client.getinfo(request).await?.into_inner());
        }
        Command::ClnListFunds { spent } => {
            let mut client = NodeClient::new(channel);
            let request = authed(ListfundsRequest { spent }, &cli.user_id)?;
            println!("{:#?}", client.list_funds(request).await?.into_inner());
        }
        Command::ClnListPeers => {
            let mut client = NodeClient::new(channel);
            let request = authed(ListpeersRequest::default(), &cli.user_id)?;
            println!("{:#?}", client.list_peers(request).await?.into_inner());
        }
    }

    Ok(())
}

fn requires_user_id(command: &Command) -> bool {
    matches!(
        command,
        Command::RegisterNode
            | Command::RecoverNode { .. }
            | Command::ListNodes
            | Command::ClnGetinfo
            | Command::ClnListFunds { .. }
            | Command::ClnListPeers
    )
}

/// Wraps `msg` in a `Request` carrying the `x-user-id` metadata header
/// ember-server's auth module requires (see bin/server/src/auth.rs). Callers
/// only reach this after `requires_user_id` + `run`'s upfront check, so
/// `user_id` is always present here.
fn authed<T>(msg: T, user_id: &Option<String>) -> Result<Request<T>, Box<dyn std::error::Error>> {
    let user_id = user_id.as_deref().expect("checked by run() before connecting");
    let mut request = Request::new(msg);
    request
        .metadata_mut()
        .insert("x-user-id", MetadataValue::try_from(user_id)?);
    Ok(request)
}
