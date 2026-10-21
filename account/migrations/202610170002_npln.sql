CREATE TABLE tenants (
    id TEXT PRIMARY KEY,
    application_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    CHECK (length(id) BETWEEN 4 AND 128)
);

CREATE TABLE npln_tokens (
    token_hash BYTEA PRIMARY KEY,
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    refresh_hash BYTEA NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX npln_tokens_pid_idx ON npln_tokens(pid);

CREATE TABLE game_sessions (
    id UUID PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    owner_pid BIGINT NOT NULL,
    capacity INTEGER NOT NULL,
    properties JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    CHECK (capacity BETWEEN 1 AND 64)
);

CREATE TABLE game_session_members (
    session_id UUID NOT NULL REFERENCES game_sessions(id) ON DELETE CASCADE,
    pid BIGINT NOT NULL,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, pid)
);

CREATE TABLE gamesync_documents (
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    document_name TEXT NOT NULL,
    owner_pid BIGINT NOT NULL,
    value BYTEA NOT NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, document_name)
);
