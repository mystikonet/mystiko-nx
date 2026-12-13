DROP INDEX IF EXISTS penne_links_penne_id_idx;

CREATE INDEX penne_links_penne_id_idx ON penne_links (penne_id) WHERE penne_id IS NOT NULL;

ALTER TABLE penne_tickets ADD COLUMN device_subject TEXT;

UPDATE penne_tickets t
SET device_subject = l.device_subject
FROM penne_links l
WHERE l.penne_id = t.penne_id AND l.baas_user_id = t.baas_user_id;

DELETE FROM penne_tickets WHERE device_subject IS NULL;

ALTER TABLE penne_tickets ALTER COLUMN device_subject SET NOT NULL;