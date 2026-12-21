CREATE TABLE switch.npln_ugc_uploads (
    uri_hash BYTEA PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    object_key TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE switch.npln_ugc_attachments (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    document_name TEXT NOT NULL,
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    object_key TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, document_name)
);