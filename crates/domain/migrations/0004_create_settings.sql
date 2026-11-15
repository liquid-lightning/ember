-- A single-row table, same singleton pattern as `ca`: at most one settings
-- row can ever exist. Read fresh on every idle-reaper tick, written by
-- `ember-cli set-idle-timeout`, so changes take effect without restarting
-- ember-server.
CREATE TABLE IF NOT EXISTS settings (
    id boolean PRIMARY KEY DEFAULT true,
    idle_timeout_secs integer NOT NULL DEFAULT 900,
    CONSTRAINT settings_singleton CHECK (id)
);
