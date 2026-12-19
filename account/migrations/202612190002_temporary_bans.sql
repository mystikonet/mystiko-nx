ALTER TABLE identity.account_bans ADD COLUMN expires_at TIMESTAMPTZ;

DROP VIEW switch.account_bans;

CREATE VIEW switch.account_bans AS
SELECT pid, reason, created_at, expires_at
FROM identity.account_bans
WHERE scope IN ('switch', 'both') AND (expires_at IS NULL OR expires_at > now());