CREATE TABLE console_profiles (
    pid BIGINT PRIMARY KEY REFERENCES accounts(pid) ON DELETE CASCADE,
    na_id TEXT NOT NULL UNIQUE,
    baas_user_id TEXT NOT NULL UNIQUE,
    nickname TEXT NOT NULL DEFAULT '',
    mii TEXT NOT NULL DEFAULT '',
    play_log TEXT NOT NULL DEFAULT '',
    nx_account TEXT NOT NULL DEFAULT '',
    avatar BYTEA,
    avatar_id TEXT,
    avatar_updated_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE console_devices (
    id TEXT PRIMARY KEY,
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    password_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX console_devices_pid_idx ON console_devices(pid);

CREATE TABLE console_oauth_codes (
    code_hash BYTEA PRIMARY KEY,
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    client_id TEXT NOT NULL,
    redirect_uri TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ
);

CREATE TABLE console_refresh_tokens (
    token_hash BYTEA PRIMARY KEY,
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    client_id TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);
