-- `auth_pubkey` is this registration's recovery identity (see
-- `domain::auth`): one node per key by construction, so a plain unique
-- index is enough for `Recover` to look a node up by it.
ALTER TABLE nodes ADD COLUMN IF NOT EXISTS auth_pubkey bytea;

CREATE UNIQUE INDEX IF NOT EXISTS nodes_auth_pubkey_idx ON nodes (auth_pubkey)
    WHERE auth_pubkey IS NOT NULL;
