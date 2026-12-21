ALTER TABLE switch.npln_matchmaking_tickets
    ADD COLUMN user_definitions_wire BYTEA NOT NULL DEFAULT ''::bytea;

CREATE TABLE switch.npln_delegation_tokens (
    token_hash BYTEA PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    delegator_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    mandatary_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    attributes_wire BYTEA NOT NULL,
    actions INTEGER[] NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX npln_delegation_tokens_expiry_idx ON switch.npln_delegation_tokens(expires_at);