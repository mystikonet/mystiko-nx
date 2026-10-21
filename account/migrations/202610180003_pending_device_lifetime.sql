DROP INDEX console_pending_devices_expires_at_idx;

ALTER TABLE console_pending_devices DROP COLUMN expires_at;
