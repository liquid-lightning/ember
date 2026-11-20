-- Testnet faucet (AssetsService::get_faucet/claim_faucet), set via
-- `ember-cli set-faucet`/`delete-faucet`. One row per asset ("lbtc" or an
-- issued asset id): how much one claim pays out, in the asset's base units
-- (ignored for "lbtc" - liquidtestnet.com always sends its own fixed
-- amount), and how long a node must wait between two claims of it.
CREATE TABLE IF NOT EXISTS faucet_assets (
    asset text PRIMARY KEY,
    amount_base_units bigint NOT NULL DEFAULT 0 CHECK (amount_base_units >= 0),
    interval_secs bigint NOT NULL CHECK (interval_secs >= 0)
);

-- Each node's last claim per asset, as unix seconds - what the cooldown is
-- measured from.
CREATE TABLE IF NOT EXISTS faucet_claims (
    node_id text NOT NULL,
    asset text NOT NULL,
    claimed_at bigint NOT NULL,
    PRIMARY KEY (node_id, asset)
);

-- Nodes the cooldown doesn't apply to (`ember-cli add-faucet-exempt`): an
-- ember node id or a node's public key, compared against both.
CREATE TABLE IF NOT EXISTS faucet_exempt_nodes (
    node_id text PRIMARY KEY
);
