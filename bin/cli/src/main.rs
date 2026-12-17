mod args;
mod client;
mod cln;
mod faucet;
mod scheduler;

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
    // Doesn't talk to ember-server at all - handle it before connecting.
    if let Command::GenAppCert {
        database_url,
        out_cert,
        out_key,
    } = &cli.command
    {
        return scheduler::gen_app_cert(database_url, out_cert, out_key).await;
    }

    if let Command::GenSwapCerts {
        database_url,
        service,
        namespace,
        secret_name,
    } = &cli.command
    {
        return scheduler::gen_swap_certs(database_url, service, namespace, secret_name).await;
    }

    if let Command::SetIdleTimeout {
        database_url,
        seconds,
    } = &cli.command
    {
        return scheduler::set_idle_timeout(database_url, *seconds).await;
    }

    if let Command::SetMaxNodes {
        database_url,
        count,
    } = &cli.command
    {
        return scheduler::set_max_nodes(database_url, *count).await;
    }

    if let Command::SetSwapService {
        database_url,
        node_id,
        addr,
    } = &cli.command
    {
        return scheduler::set_swap_service(database_url, node_id.clone(), addr.clone()).await;
    }

    match &cli.command {
        Command::SetPricePair {
            database_url,
            from_asset,
            to_asset,
            rate_ppm,
            fee_base_msat,
            one_way,
        } => {
            return scheduler::set_price_pair(
                database_url,
                from_asset,
                to_asset,
                *rate_ppm,
                *fee_base_msat,
                *one_way,
            )
            .await;
        }
        Command::DeletePricePair {
            database_url,
            from_asset,
            to_asset,
            one_way,
        } => {
            return scheduler::delete_price_pair(database_url, from_asset, to_asset, *one_way).await
        }
        Command::ListPricePairs { database_url } => {
            return scheduler::list_price_pairs(database_url).await;
        }
        Command::SetFaucet {
            database_url,
            asset,
            amount,
            precision,
            interval,
        } => {
            return faucet::set_faucet(
                database_url,
                asset,
                amount.as_deref(),
                *precision,
                interval,
            )
            .await;
        }
        Command::DeleteFaucet {
            database_url,
            asset,
        } => {
            return faucet::delete_faucet(database_url, asset).await;
        }
        Command::ListFaucets { database_url } => return faucet::list_faucets(database_url).await,
        Command::AddFaucetExempt {
            database_url,
            node_id,
        } => return faucet::add_exempt(database_url, node_id).await,
        Command::RemoveFaucetExempt {
            database_url,
            node_id,
        } => return faucet::remove_exempt(database_url, node_id).await,
        Command::ListFaucetExempt { database_url } => {
            return faucet::list_exempt(database_url).await;
        }
        _ => {}
    }

    if cli.command.requires_user_id() && cli.user_id.is_none() {
        return Err("this command requires --user-id (or EMBER_CLI_USER_ID)".into());
    }

    let channel = client::connect(cli.addr).await?;

    match cli.command {
        Command::GetChallenge => scheduler::get_challenge(channel).await,
        Command::Register => scheduler::register(channel, &cli.user_id).await,
        Command::Recover { mnemonic } => scheduler::recover(channel, &cli.user_id, mnemonic).await,
        Command::NodeInfo { node_id } => scheduler::node_info(channel, node_id).await,
        Command::ListNodes => scheduler::list_nodes(channel, &cli.user_id).await,
        Command::DeleteNode { node_id } => scheduler::delete_node(channel, node_id).await,
        Command::ClnGetinfo => cln::getinfo(channel, &cli.user_id).await,
        Command::ClnListFunds { spent } => cln::list_funds(channel, &cli.user_id, spent).await,
        Command::ClnListPeers => cln::list_peers(channel, &cli.user_id).await,
        Command::GenAppCert { .. } => unreachable!("handled before connecting"),
        Command::GenSwapCerts { .. } => unreachable!("handled before connecting"),
        Command::SetIdleTimeout { .. } => unreachable!("handled before connecting"),
        Command::SetMaxNodes { .. } => unreachable!("handled before connecting"),
        Command::SetSwapService { .. }
        | Command::SetPricePair { .. }
        | Command::DeletePricePair { .. }
        | Command::ListPricePairs { .. }
        | Command::SetFaucet { .. }
        | Command::DeleteFaucet { .. }
        | Command::ListFaucets { .. }
        | Command::AddFaucetExempt { .. }
        | Command::RemoveFaucetExempt { .. }
        | Command::ListFaucetExempt { .. } => unreachable!("handled before connecting"),
    }
}
