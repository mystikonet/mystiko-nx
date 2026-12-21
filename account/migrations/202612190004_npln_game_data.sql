CREATE TABLE switch.npln_save_records (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    name TEXT NOT NULL,
    payload BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, owner_pid)
);

INSERT INTO switch.tenants (id, application_id, display_name, enabled)
VALUES ('t-dce9377b-lp1', '0100c2500fc20000', 'Splatoon 3', TRUE)
ON CONFLICT (id) DO NOTHING;

CREATE TABLE switch.npln_ugc_documents (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    name TEXT NOT NULL,
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    payload BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, name)
);

CREATE INDEX npln_ugc_documents_owner_idx ON switch.npln_ugc_documents(tenant_id, owner_pid);

CREATE TABLE switch.npln_presences (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    payload BYTEA NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, pid)
);

CREATE TABLE switch.npln_fest_entries (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    fest_id TEXT NOT NULL,
    team TEXT NOT NULL,
    region TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, pid, fest_id)
);

CREATE TABLE switch.npln_game_session_aliases (
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    code TEXT NOT NULL,
    session_id UUID NOT NULL REFERENCES switch.game_sessions(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, code),
    UNIQUE (tenant_id, session_id)
);

CREATE TABLE switch.npln_matchmaking_tickets (
    id UUID PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    matchmaking_config TEXT NOT NULL,
    session_id UUID REFERENCES switch.game_sessions(id) ON DELETE SET NULL,
    state INTEGER NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX npln_matchmaking_pending_idx ON switch.npln_matchmaking_tickets(tenant_id, matchmaking_config, created_at) WHERE state = 1;