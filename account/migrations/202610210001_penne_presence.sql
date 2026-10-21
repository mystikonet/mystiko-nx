ALTER TABLE penne_links ADD COLUMN penne_id TEXT;
ALTER TABLE penne_links ADD COLUMN password_hash BYTEA;
CREATE UNIQUE INDEX penne_links_penne_id_idx ON penne_links (penne_id) WHERE penne_id IS NOT NULL;

CREATE TABLE penne_tickets (
    ticket_hash BYTEA PRIMARY KEY,
    penne_id TEXT NOT NULL,
    baas_user_id TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX penne_tickets_expires_at_idx ON penne_tickets (expires_at);

CREATE TABLE console_presence (
    baas_user_id TEXT PRIMARY KEY,
    session_id UUID NOT NULL,
    state TEXT NOT NULL,
    extras JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    logout_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX console_presence_expires_at_idx ON console_presence (expires_at);

CREATE TABLE console_play_histories (
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    application_id TEXT NOT NULL,
    acd_index INTEGER NOT NULL DEFAULT 0,
    duration_sec BIGINT NOT NULL,
    started_at TIMESTAMPTZ NOT NULL,
    ended_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (pid, session_id)
);
CREATE INDEX console_play_histories_app_idx ON console_play_histories (pid, application_id);
