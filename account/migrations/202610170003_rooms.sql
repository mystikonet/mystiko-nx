ALTER TABLE game_sessions ADD COLUMN matchmaking_config TEXT NOT NULL DEFAULT '';
ALTER TABLE game_sessions ADD COLUMN password TEXT NOT NULL DEFAULT '';
ALTER TABLE game_sessions ADD COLUMN is_public BOOLEAN NOT NULL DEFAULT TRUE;
ALTER TABLE game_sessions ADD COLUMN properties_wire BYTEA NOT NULL DEFAULT ''::bytea;
ALTER TABLE game_sessions ADD COLUMN relay_host TEXT NOT NULL DEFAULT '';
ALTER TABLE game_sessions ADD COLUMN relay_port INTEGER NOT NULL DEFAULT 0;

CREATE TABLE game_session_tickets (
    id UUID PRIMARY KEY,
    session_id UUID NOT NULL REFERENCES game_sessions(id) ON DELETE CASCADE,
    owner_pid BIGINT NOT NULL,
    tenant_id TEXT NOT NULL REFERENCES tenants(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
