-- Cap on how many nodes can exist at once (regardless of phase - a
-- provisioning or idle-stopped node still holds a PVC/StatefulSet).
-- Register refuses once `nodes` hits this count. Same singleton `settings`
-- row as idle_timeout_secs; the column's own DEFAULT keeps `max_nodes()`'s
-- lazy-insert consistent whichever setting is read first.
ALTER TABLE settings ADD COLUMN IF NOT EXISTS max_nodes integer NOT NULL DEFAULT 20;
