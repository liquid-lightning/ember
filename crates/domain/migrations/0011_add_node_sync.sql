-- Scheduled catch-up syncs of stopped nodes (bin/server/src/node_sync.rs).
-- last_synced_at: when the node was last known to be at the chain tip.
-- sync_attempted_at: when a catch-up last started, to space out retries.
-- sync_until: lease held while a catch-up runs; the idle reaper leaves the
-- node alone until then. It expires on its own if ember-server dies.
ALTER TABLE nodes ADD COLUMN IF NOT EXISTS last_synced_at timestamptz;
ALTER TABLE nodes ADD COLUMN IF NOT EXISTS sync_attempted_at timestamptz;
ALTER TABLE nodes ADD COLUMN IF NOT EXISTS sync_until timestamptz;

-- The best guess for existing nodes: they were stopped soon after this.
UPDATE nodes SET last_synced_at = last_active_at WHERE last_synced_at IS NULL;

ALTER TABLE nodes ALTER COLUMN last_synced_at SET DEFAULT now();
ALTER TABLE nodes ALTER COLUMN last_synced_at SET NOT NULL;
