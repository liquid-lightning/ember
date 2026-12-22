use clap::{Parser, Subcommand};

/// CLI for ember-server: node lifecycle (Scheduler) plus a few common CLN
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
    /// Mint the static "app" identity cert ember-client bakes into its own
    /// binary for pre-auth calls (see `domain::ca::CertificateAuthority::
    /// issue_app_cert`). Talks to the database directly, not to
    /// ember-server's gRPC endpoint — run it once per ember deployment,
    /// not per app install.
    GenAppCert {
        /// Postgres connection string ember-server itself uses
        /// (`DATABASE_URL`)
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long, default_value = "app-cert.pem")]
        out_cert: std::path::PathBuf,
        #[arg(long, default_value = "app-key.pem")]
        out_key: std::path::PathBuf,
    },
    /// Prints a Kubernetes Secret (YAML, to stdout) holding cln-grpc
    /// certificates for the swap-service node, issued by ember's own CA,
    /// so ember-server's explorer can reach that node over mTLS like any
    /// per-user node. Pipe it straight into the cluster:
    /// `ember-cli gen-swap-certs | kubectl apply -f -`, then restart
    /// cln-swap (the infra repo's cln-swap manifest copies the Secret in on start). The
    /// output holds the CA key, as every node's Secret does (cln-grpc
    /// refuses to start without it): don't save it anywhere. Talks to the
    /// database directly, not to ember-server's gRPC endpoint.
    GenSwapCerts {
        /// Postgres connection string ember-server itself uses
        /// (`DATABASE_URL`)
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        /// The swap node's Service name - its certificate is issued for
        /// `<service>.<namespace>.svc.cluster.local`.
        #[arg(long, default_value = "cln-swap")]
        service: String,
        #[arg(long, default_value = "ember-nodes")]
        namespace: String,
        /// Name of the Secret to print.
        #[arg(long, default_value = "cln-swap-certs")]
        secret_name: String,
    },
    /// Changes the idle-shutdown threshold (default 900s / 15 min):
    /// ember-server scales a node's pod to 0 replicas after this long with
    /// no proxied CLN RPC, and back up on next use. Read live by the idle
    /// reaper on every tick - no server restart needed. Talks to the
    /// database directly, not to ember-server's gRPC endpoint.
    SetIdleTimeout {
        /// Postgres connection string ember-server itself uses
        /// (`DATABASE_URL`)
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        /// New idle timeout, in seconds.
        seconds: i32,
    },
    /// Changes the maximum number of nodes that can exist at once (default
    /// 20) - `Register` refuses once the cap is reached. Counts every node
    /// regardless of phase, since a provisioning or idle-stopped node still
    /// holds a PVC/StatefulSet. Read live by `Register` on every call - no
    /// server restart needed. Talks to the database directly, not to
    /// ember-server's gRPC endpoint.
    SetMaxNodes {
        /// Postgres connection string ember-server itself uses
        /// (`DATABASE_URL`)
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        /// New maximum node count.
        count: i32,
    },
    /// Sets (or clears) the shared swap-service node every freshly
    /// provisioned node gets peer-connected to by default (no channel -
    /// see scheduler_service.rs's connect_to_swap_service) and is told to
    /// trust for cross-asset swaps (ASSETSWAP_PROVIDER). Empty/unconfigured
    /// by default. Read live - no server restart needed. Talks to the
    /// database directly, not to ember-server's gRPC endpoint. Pass
    /// neither --node-id nor --addr to clear it back to unconfigured.
    SetSwapService {
        /// Postgres connection string ember-server itself uses
        /// (`DATABASE_URL`)
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        /// The swap-service node's own node id (pubkey).
        #[arg(long)]
        node_id: Option<String>,
        /// The swap-service node's address, as `host:port`.
        #[arg(long)]
        addr: Option<String>,
    },
    /// Sets (or replaces) the quotable pair paying `--from-asset` for
    /// `--to-asset`: how many msat of `--from-asset` are required per
    /// 1_000_000 msat of `--to-asset` (`--rate-ppm`), plus a flat
    /// `--fee-base-msat` of `--from-asset`. Also sets the reverse pair at
    /// the same price (rate 1e12 / rate-ppm, fee converted, both rounded
    /// up in the swap provider's favour) unless `--one-way`. Several assets
    /// can pay for the same `--to-asset`, each its own pair. Every node's
    /// pricetiers-plugin polls these from ember-server - no node restart
    /// needed. Asset ids are opaque strings ("lbtc" for L-BTC). Talks to
    /// the database directly, not to ember-server's gRPC endpoint.
    SetPricePair {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        from_asset: String,
        #[arg(long)]
        to_asset: String,
        #[arg(long)]
        rate_ppm: u64,
        #[arg(long, default_value_t = 0)]
        fee_base_msat: u64,
        /// Leave the reverse pair (`--to-asset` paying for `--from-asset`)
        /// as it is.
        #[arg(long)]
        one_way: bool,
    },
    /// Removes the pair paying `--from-asset` for `--to-asset`, and its
    /// reverse unless `--one-way`. Talks to the database directly.
    DeletePricePair {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        from_asset: String,
        #[arg(long)]
        to_asset: String,
        #[arg(long)]
        one_way: bool,
    },
    /// Lists every quotable pair. Talks to the database directly.
    ListPricePairs {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
    },
    /// Sets (or replaces) the testnet faucet for `--asset` ("lbtc" or an
    /// issued asset id): `--amount` whole units per claim (with the asset's
    /// `--precision`, default 8), and `--interval` between two claims by
    /// the same node, e.g. 90s, 30m, 24h, 7d (bare number = seconds).
    /// Issued assets are paid from ember-server's elementsd faucet wallet;
    /// "lbtc" comes from liquidtestnet.com, which always sends its own
    /// 100 000 sats - `--amount` isn't used for it. Talks to the database
    /// directly; ember-server picks changes up on the next request.
    SetFaucet {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        asset: String,
        /// Whole units per claim, e.g. 10 or 0.5. Required except for lbtc.
        #[arg(long)]
        amount: Option<String>,
        #[arg(long, default_value_t = 8)]
        precision: u32,
        #[arg(long)]
        interval: String,
    },
    /// Removes `--asset`'s faucet. Talks to the database directly.
    DeleteFaucet {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        asset: String,
    },
    /// Lists every faucet. Talks to the database directly.
    ListFaucets {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
    },
    /// Lets a node claim from every faucet without waiting: `--node-id` is
    /// an ember node id or the node's public key (what the app shows as
    /// Node ID). Talks to the database directly.
    AddFaucetExempt {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        node_id: String,
    },
    /// Puts a node back under the faucet cooldown. Talks to the database
    /// directly.
    RemoveFaucetExempt {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
        #[arg(long)]
        node_id: String,
    },
    /// Lists the nodes exempt from the faucet cooldown. Talks to the
    /// database directly.
    ListFaucetExempt {
        #[arg(long, env = "DATABASE_URL")]
        database_url: String,
    },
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
