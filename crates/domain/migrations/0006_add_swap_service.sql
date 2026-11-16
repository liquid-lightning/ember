-- The shared swap-service node ember-server connects every freshly
-- provisioned node to by default (peer-connect only, no channel - see
-- scheduler_service.rs's connect_to_swap_service). Nullable, no default:
-- unconfigured (NULL) is itself the correct default, unlike
-- idle_timeout_secs/max_nodes which always have a concrete value. Same
-- singleton `settings` row. Set via `ember-cli set-swap-service`.
ALTER TABLE settings ADD COLUMN IF NOT EXISTS swap_service_node_id text;
ALTER TABLE settings ADD COLUMN IF NOT EXISTS swap_service_addr text;
