ALTER TABLE switch.npln_matchmaking_tickets ADD COLUMN user_definition_wire BYTEA NOT NULL DEFAULT ''::bytea;
ALTER TABLE switch.npln_matchmaking_tickets ADD COLUMN matched_at TIMESTAMPTZ;

CREATE TABLE switch.npln_bankara_challenges (
    id UUID PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES switch.tenants(id),
    owner_pid BIGINT NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    payload BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX npln_bankara_challenges_owner_idx ON switch.npln_bankara_challenges(tenant_id, owner_pid, created_at);