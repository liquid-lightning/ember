CREATE TABLE IF NOT EXISTS nodes (
    id uuid PRIMARY KEY,
    user_id text NOT NULL,
    namespace text NOT NULL,
    phase text NOT NULL,
    grpc_addr text NOT NULL,
    cert_secret_ref text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- A single-row table: `id` defaults to (and is constrained to) `true`, so at
-- most one CA can ever be stored. ember's own long-lived signing identity,
-- not a node record.
CREATE TABLE IF NOT EXISTS ca (
    id boolean PRIMARY KEY DEFAULT true,
    ca_cert_pem text NOT NULL,
    ca_key_pem text NOT NULL,
    CONSTRAINT ca_singleton CHECK (id)
);
