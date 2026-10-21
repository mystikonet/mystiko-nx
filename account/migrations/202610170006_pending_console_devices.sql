CREATE TABLE console_pending_devices (
    id TEXT PRIMARY KEY,
    password_hash TEXT NOT NULL,
    baas_user_id TEXT NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL DEFAULT now() + interval '1 hour'
);

CREATE INDEX console_pending_devices_expires_at_idx ON console_pending_devices(expires_at);
