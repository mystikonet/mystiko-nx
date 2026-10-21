CREATE TABLE bcat_bundles (
    title_id TEXT PRIMARY KEY,
    bundle BYTEA NOT NULL,
    sha256 TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (title_id ~ '^[0-9a-f]{16}$'),
    CHECK (octet_length(bundle) BETWEEN 4 AND 33554432)
);
