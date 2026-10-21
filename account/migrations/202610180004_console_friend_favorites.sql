CREATE TABLE console_friend_favorites (
    owner_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    friend_pid BIGINT NOT NULL REFERENCES accounts(pid) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (owner_pid, friend_pid),
    CHECK (owner_pid <> friend_pid)
);
