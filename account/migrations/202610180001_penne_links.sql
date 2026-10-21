CREATE TABLE penne_links (
    account_id TEXT PRIMARY KEY,
    baas_user_id TEXT NOT NULL,
    device_subject TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX penne_links_device_subject_idx ON penne_links (device_subject);
