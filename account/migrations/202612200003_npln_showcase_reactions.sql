CREATE TABLE switch.npln_showcase_reactions (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    kind TEXT NOT NULL CHECK (kind IN ('locker', 'canola')),
    document_name TEXT NOT NULL,
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, kind, document_name, owner_pid)
);