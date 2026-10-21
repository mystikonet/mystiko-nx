ALTER TABLE accounts ADD COLUMN is_guest BOOLEAN NOT NULL DEFAULT FALSE;

CREATE TABLE desktop_presence (
    pid BIGINT PRIMARY KEY REFERENCES accounts(pid) ON DELETE CASCADE,
    status INTEGER NOT NULL,
    app_id TEXT NOT NULL DEFAULT '',
    app_detail TEXT NOT NULL DEFAULT '',
    app_field BYTEA NOT NULL DEFAULT ''::bytea,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX desktop_presence_active_idx ON desktop_presence(expires_at, app_id);

CREATE TABLE desktop_history (
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    title_id TEXT NOT NULL,
    name TEXT NOT NULL,
    icon TEXT NOT NULL DEFAULT '',
    seconds BIGINT NOT NULL DEFAULT 0,
    last_played TIMESTAMPTZ NOT NULL,
    PRIMARY KEY(pid, title_id)
);
CREATE INDEX desktop_history_recent_idx ON desktop_history(pid, last_played DESC);

CREATE TABLE desktop_invitations (
    id UUID PRIMARY KEY,
    sender_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    recipient_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    title_id TEXT NOT NULL,
    user_data TEXT NOT NULL,
    description TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX desktop_invitations_inbox_idx ON desktop_invitations(recipient_pid, expires_at);

CREATE TABLE desktop_reports (
    id UUID PRIMARY KEY,
    reporter_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    target_pid BIGINT REFERENCES accounts(pid) ON DELETE SET NULL,
    kind TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    comment TEXT NOT NULL DEFAULT '',
    error_code TEXT NOT NULL DEFAULT '',
    game TEXT NOT NULL DEFAULT '',
    version TEXT NOT NULL DEFAULT '',
    log_tail TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX desktop_reports_rate_idx ON desktop_reports(reporter_pid, created_at DESC);

CREATE TABLE desktop_saves (
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    title_id TEXT NOT NULL,
    bundle BYTEA NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY(pid, title_id)
);

CREATE TABLE desktop_shader_bundles (
    title_id TEXT PRIMARY KEY,
    bundle BYTEA NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE desktop_fest_logo (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    logo TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
