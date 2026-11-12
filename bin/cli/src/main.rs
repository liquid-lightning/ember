mod args;
mod client;
mod cln;
mod orchestrator;

use clap::Parser;

use args::{Cli, Command};
use client::CliError;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli).await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<(), CliError> {
    if cli.command.requires_user_id() && cli.user_id.is_none() {
        return Err("this command requires --user-id (or EMBER_CLI_USER_ID)".into());
    }

    let channel = client::connect(cli.addr).await?;

    match cli.command {
        Command::GetChallenge => orchestrator::get_challenge(channel).await,
        Command::Register => orchestrator::register(channel, &cli.user_id).await,
        Command::Recover { mnemonic } => {
            orchestrator::recover(channel, &cli.user_id, mnemonic).await
        }
        Command::NodeInfo { node_id } => orchestrator::node_info(channel, node_id).await,
        Command::ListNodes => orchestrator::list_nodes(channel, &cli.user_id).await,
        Command::DeleteNode { node_id } => orchestrator::delete_node(channel, node_id).await,
        Command::ClnGetinfo => cln::getinfo(channel, &cli.user_id).await,
        Command::ClnListFunds { spent } => cln::list_funds(channel, &cli.user_id, spent).await,
        Command::ClnListPeers => cln::list_peers(channel, &cli.user_id).await,
    }
}
