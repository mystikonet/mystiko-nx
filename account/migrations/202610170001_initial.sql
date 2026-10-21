CREATE SEQUENCE account_pid_seq START WITH 1800000000;

CREATE TABLE accounts (
    pid BIGINT PRIMARY KEY DEFAULT nextval('account_pid_seq'),
    username TEXT NOT NULL UNIQUE,
    email TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    nex_password TEXT NOT NULL,
    friend_code TEXT NOT NULL UNIQUE,
    email_verified BOOLEAN NOT NULL DEFAULT FALSE,
    disabled BOOLEAN NOT NULL DEFAULT FALSE,
    account_level INTEGER NOT NULL DEFAULT 0,
    mii_name TEXT NOT NULL DEFAULT '',
    profile JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (pid BETWEEN 1 AND 2147483647)
);

CREATE UNIQUE INDEX accounts_email_lower_idx ON accounts (lower(email));
CREATE UNIQUE INDEX accounts_username_lower_idx ON accounts (lower(username));

CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    token_hash BYTEA NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX sessions_pid_idx ON sessions(pid);

CREATE TABLE friendships (
    pid_low BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    pid_high BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (pid_low, pid_high),
    CHECK (pid_low < pid_high)
);

CREATE TABLE friend_requests (
    sender_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    recipient_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (sender_pid, recipient_pid),
    CHECK (sender_pid <> recipient_pid)
);

CREATE TABLE account_bans (
    pid BIGINT PRIMARY KEY REFERENCES accounts(pid) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
