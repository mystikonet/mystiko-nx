CREATE TABLE moderation_audit (
    id BIGSERIAL PRIMARY KEY,
    editor_subject TEXT NOT NULL,
    target_pid BIGINT NOT NULL,
    action TEXT NOT NULL,
    changes JSONB NOT NULL DEFAULT '{}'::jsonb,
    reason TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX moderation_audit_target_idx ON moderation_audit(target_pid, created_at DESC);