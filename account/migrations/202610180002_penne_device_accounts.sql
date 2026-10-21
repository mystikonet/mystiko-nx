CREATE TABLE penne_device_accounts (
    device_subject TEXT PRIMARY KEY,
    baas_user_id TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
