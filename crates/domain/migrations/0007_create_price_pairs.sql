-- The quotable asset pairs every node's pricetiers-plugin serves - ember is
-- the source of truth, each node polls them from ember-server's internal
-- HTTP endpoint (bin/server/src/internal_http.rs). Keyed by to_asset: the
-- plugin's own `pricetiers` lookup finds the pair by the asset an invoice
-- requires, so at most one quotable pair per to_asset. Set via
-- `ember-cli set-price-pair`.
CREATE TABLE IF NOT EXISTS price_pairs (
    to_asset text PRIMARY KEY,
    from_asset text NOT NULL,
    rate_ppm bigint NOT NULL CHECK (rate_ppm > 0),
    fee_base_msat bigint NOT NULL DEFAULT 0 CHECK (fee_base_msat >= 0)
);
