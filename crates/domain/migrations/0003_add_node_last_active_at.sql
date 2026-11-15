ALTER TABLE nodes ADD COLUMN IF NOT EXISTS last_active_at timestamptz;

UPDATE nodes SET last_active_at = now() WHERE last_active_at IS NULL;
