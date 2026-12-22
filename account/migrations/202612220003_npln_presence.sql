ALTER TABLE switch.npln_presences
    ADD COLUMN stream_id uuid,
    ADD COLUMN playing boolean NOT NULL DEFAULT false;

CREATE INDEX npln_playing_expiry ON switch.npln_presences (expires_at) WHERE playing;

CREATE VIEW switch.npln_playing AS
SELECT DISTINCT ON (p.pid) p.pid, lower(t.application_id) AS app_id,
       t.display_name, p.updated_at
FROM switch.npln_presences p JOIN switch.tenants t ON t.id=p.tenant_id
WHERE p.playing AND p.expires_at>now() AND t.enabled
ORDER BY p.pid, p.updated_at DESC, p.tenant_id;

CREATE FUNCTION switch.notify_npln_presence() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD.playing=NEW.playing
       AND OLD.stream_id IS NOT DISTINCT FROM NEW.stream_id THEN
        RETURN NULL;
    END IF;
    IF NEW.playing OR (TG_OP='UPDATE' AND OLD.playing) THEN
        PERFORM pg_notify('mystiko_presence', 'npln:' || NEW.pid::text);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER npln_presence_change AFTER INSERT OR UPDATE OF playing,stream_id
ON switch.npln_presences FOR EACH ROW EXECUTE FUNCTION switch.notify_npln_presence();
