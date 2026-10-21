CREATE TABLE scsi_archives (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    nsa_id TEXT NOT NULL,
    application_id TEXT NOT NULL,
    status TEXT NOT NULL,
    datatype INTEGER NOT NULL DEFAULT 0,
    data JSONB NOT NULL DEFAULT '{}'::jsonb,
    key_seed_package TEXT,
    timeout_at BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (length(nsa_id) BETWEEN 1 AND 128),
    CHECK (length(application_id) BETWEEN 1 AND 64),
    CHECK (status IN ('uploading', 'fixed'))
);

CREATE INDEX scsi_archives_owner_idx ON scsi_archives (nsa_id, application_id, status);

CREATE TABLE scsi_components (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    archive_id BIGINT NOT NULL REFERENCES scsi_archives(id) ON DELETE CASCADE,
    component_index INTEGER NOT NULL,
    datatype TEXT NOT NULL,
    status TEXT NOT NULL,
    archive_size BIGINT,
    encoded_archive_digest TEXT,
    blob_size BIGINT,
    CHECK (status IN ('hand_over', 'uploading', 'fixed')),
    UNIQUE (archive_id, component_index)
);
