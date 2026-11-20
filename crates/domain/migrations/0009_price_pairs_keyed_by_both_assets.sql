-- Key price pairs by (from_asset, to_asset) rather than to_asset alone, so
-- several assets can pay for the same one (e.g. both USDT and another
-- issued asset paying an L-BTC invoice), and a pair and its reverse can
-- coexist. pricetiers-plugin picks the pair by the asset the payer pays
-- with (`pricetiers`'s from_asset). Existing rows are kept as they are.
ALTER TABLE price_pairs DROP CONSTRAINT price_pairs_pkey;
ALTER TABLE price_pairs ADD PRIMARY KEY (from_asset, to_asset);
ALTER TABLE price_pairs ADD CONSTRAINT price_pairs_distinct_assets CHECK (from_asset <> to_asset);
