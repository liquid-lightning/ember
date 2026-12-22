-- The node's own Lightning node ID (compressed secp256k1 pubkey, as CLN's
-- `getinfo` reports it), distinct from `auth_pubkey`, the client's login
-- key. The swap node knows a peer only by this ID, so waking a stopped node
-- for an incoming HTLC (`Wake/WakeNode`) looks nodes up by it. Filled in
-- from `getinfo` once the node first runs; NULL until then.
ALTER TABLE nodes ADD COLUMN IF NOT EXISTS ln_node_id bytea;

CREATE UNIQUE INDEX IF NOT EXISTS nodes_ln_node_id_idx ON nodes (ln_node_id)
    WHERE ln_node_id IS NOT NULL;
