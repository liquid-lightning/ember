use clap::{Parser, Subcommand};

/// CLI for ember-server: node lifecycle (Orchestrator) plus a few common CLN
/// calls proxied straight through to the caller's node. Not a full CLN
/// client - see proto/cln/node.proto for everything else `Node` exposes.
#[derive(Parser)]
#[command(name = "ember-cli")]
pub struct Cli {
    /// ember-server gRPC address
    #[arg(
        long,
        global = true,
        env = "EMBER_CLI_ADDR",
        default_value = "http://localhost:50051"
    )]
    pub addr: String,

    /// Caller identity sent as the x-user-id metadata header. Required by
    /// register, recover, list-nodes, and the cln-* commands;
    /// node-info and delete-node don't check it (see bin/server/src/auth.rs).
    #[arg(long, global = true, env = "EMBER_CLI_USER_ID")]
    pub user_id: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Get a fresh challenge nonce (shape parity with GL only --
    /// nothing currently verifies a signature over it)
    GetChallenge,
    /// Register a new node, returning its id and recovery mnemonic
    Register,
    /// Recover a previously registered node from its mnemonic
    Recover { mnemonic: String },
    /// Get a node's current status
    NodeInfo { node_id: String },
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

impl Command {
    /// Whether ember-server's auth module requires `x-user-id` for this
    /// command (see bin/server/src/auth.rs).
    pub fn requires_user_id(&self) -> bool {
        matches!(
            self,
            Command::Register
                | Command::Recover { .. }
                | Command::ListNodes
                | Command::ClnGetinfo
                | Command::ClnListFunds { .. }
                | Command::ClnListPeers
        )
    }
}
