CREATE TABLE switch.npln_showcase_documents (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    kind TEXT NOT NULL CHECK (kind IN ('locker', 'canola')),
    document_type TEXT NOT NULL,
    name TEXT NOT NULL,
    region TEXT,
    uid TEXT,
    payload BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, name)
);

CREATE INDEX npln_showcase_lookup_idx ON switch.npln_showcase_documents (tenant_id, kind, document_type, region);