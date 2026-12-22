CREATE TABLE switch.penne_registrations (
    penne_id text PRIMARY KEY,
    device_subject text NOT NULL,
    password_hash bytea,
    created_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz
);
INSERT INTO switch.penne_registrations(penne_id,device_subject,password_hash)
SELECT DISTINCT ON (penne_id) penne_id,device_subject,password_hash FROM switch.penne_links
WHERE penne_id IS NOT NULL ORDER BY penne_id,created_at DESC;

CREATE TABLE switch.penne_notification_tokens (
    token_hash bytea PRIMARY KEY,
    penne_id text NOT NULL REFERENCES switch.penne_registrations,
    account_id text NOT NULL,
    application_id text NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now()+interval '90 days'
);
CREATE TABLE switch.penne_subscriptions (
    penne_id text NOT NULL REFERENCES switch.penne_registrations,
    topic text NOT NULL,
    PRIMARY KEY (penne_id,topic)
);
CREATE TABLE switch.penne_outbox (
    id text NOT NULL DEFAULT gen_random_uuid()::text,
    recipient_pid bigint NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    source_pid bigint REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    kind text NOT NULL,
    payload jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL DEFAULT now()+interval '10 minutes',
    PRIMARY KEY(recipient_pid,id)
);
CREATE INDEX penne_outbox_expiry ON switch.penne_outbox(expires_at);
CREATE TABLE switch.penne_receipts (
    recipient_pid bigint NOT NULL,
    id text NOT NULL,
    account_id text NOT NULL,
    delivered_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY(recipient_pid,id,account_id),
    FOREIGN KEY(recipient_pid,id) REFERENCES switch.penne_outbox ON DELETE CASCADE
);

CREATE FUNCTION switch.trim_penne_outbox() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    queued integer;
BEGIN
    IF EXISTS (SELECT FROM switch.penne_outbox WHERE recipient_pid=NEW.recipient_pid AND id=NEW.id) THEN
        RETURN NULL;
    END IF;
    IF NEW.kind='presence_updated' THEN
        DELETE FROM switch.penne_outbox o WHERE o.recipient_pid=NEW.recipient_pid
            AND o.kind=NEW.kind AND o.source_pid=NEW.source_pid AND NOT EXISTS
                (SELECT FROM switch.penne_receipts r WHERE r.recipient_pid=o.recipient_pid AND r.id=o.id);
    END IF;
    SELECT count(*) INTO queued FROM switch.penne_outbox o
        WHERE o.recipient_pid=NEW.recipient_pid AND o.expires_at>now() AND NOT EXISTS
            (SELECT FROM switch.penne_receipts r WHERE r.recipient_pid=o.recipient_pid AND r.id=o.id);
    IF queued >= 128 THEN
        DELETE FROM switch.penne_outbox WHERE recipient_pid=NEW.recipient_pid AND id=(
            SELECT o.id FROM switch.penne_outbox o WHERE o.recipient_pid=NEW.recipient_pid
              AND o.expires_at>now() AND o.kind='presence_updated' AND NOT EXISTS
                (SELECT FROM switch.penne_receipts r WHERE r.recipient_pid=o.recipient_pid AND r.id=o.id)
            ORDER BY o.created_at LIMIT 1);
        IF NOT FOUND THEN RETURN NULL; END IF;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER penne_capacity BEFORE INSERT ON switch.penne_outbox
    FOR EACH ROW EXECUTE FUNCTION switch.trim_penne_outbox();

CREATE FUNCTION switch.queue_penne_social() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='friend_requests' THEN
        IF TG_OP='INSERT' THEN
            INSERT INTO switch.penne_outbox(recipient_pid,source_pid,kind)
            VALUES(NEW.recipient_pid,NEW.sender_pid,'friend_request_received');
        ELSE
            DELETE FROM switch.penne_outbox WHERE recipient_pid=OLD.recipient_pid
              AND source_pid=OLD.sender_pid AND kind='friend_request_received';
        END IF;
    ELSIF TG_TABLE_NAME='desktop_invitations' THEN
        IF TG_OP='INSERT' THEN
            INSERT INTO switch.penne_outbox(recipient_pid,source_pid,id,kind,payload,expires_at)
            VALUES(NEW.recipient_pid,NEW.sender_pid,NEW.id::text,'friend_invitation_received',
                jsonb_build_object('invitationId',NEW.id,'applicationId',NEW.title_id),NEW.expires_at);
        ELSE
            DELETE FROM switch.penne_outbox WHERE recipient_pid=OLD.recipient_pid AND id=OLD.id::text;
        END IF;
    ELSIF TG_TABLE_NAME='friendships' THEN
        DELETE FROM switch.penne_muted_presence WHERE (recipient_pid,source_pid) IN ((OLD.pid_low,OLD.pid_high),(OLD.pid_high,OLD.pid_low));
        INSERT INTO switch.penne_outbox(recipient_pid,source_pid,kind)
        SELECT p.pid,q.pid,'friend_deleted' FROM identity.accounts p,identity.accounts q
          WHERE (p.pid,q.pid) IN ((OLD.pid_low,OLD.pid_high),(OLD.pid_high,OLD.pid_low));
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER penne_request AFTER INSERT OR DELETE ON switch.friend_requests
    FOR EACH ROW EXECUTE FUNCTION switch.queue_penne_social();
CREATE TRIGGER penne_invitation AFTER INSERT OR DELETE ON switch.desktop_invitations
    FOR EACH ROW EXECUTE FUNCTION switch.queue_penne_social();
CREATE TRIGGER penne_deleted AFTER DELETE ON switch.friendships
    FOR EACH ROW EXECUTE FUNCTION switch.queue_penne_social();
CREATE TABLE switch.penne_muted_presence (
    recipient_pid bigint NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    source_pid bigint NOT NULL REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    PRIMARY KEY(recipient_pid,source_pid)
);

CREATE FUNCTION switch.penne_associate(id_arg text, device_arg text, digest_arg bytea, provisional boolean)
RETURNS boolean LANGUAGE plpgsql AS $$
BEGIN
    IF id_arg = '' OR device_arg = '' OR length(id_arg)>256 THEN RETURN false; END IF;
    INSERT INTO switch.penne_registrations AS r(penne_id,device_subject,password_hash)
    SELECT id_arg,device_arg,digest_arg
    WHERE provisional OR digest_arg IS NOT NULL OR EXISTS(
        SELECT FROM switch.penne_registrations WHERE penne_id=id_arg AND password_hash IS NOT NULL)
    ON CONFLICT(penne_id) DO UPDATE SET password_hash=coalesce(r.password_hash,excluded.password_hash)
    WHERE r.revoked_at IS NULL AND r.device_subject=device_arg
      AND (digest_arg IS NULL OR r.password_hash IS NULL OR r.password_hash=digest_arg);
    RETURN FOUND;
END $$;

CREATE FUNCTION switch.penne_unlink() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR (NEW.penne_id,NEW.baas_user_id) IS DISTINCT FROM (OLD.penne_id,OLD.baas_user_id) THEN
        DELETE FROM switch.penne_notification_tokens WHERE penne_id=OLD.penne_id AND account_id=OLD.account_id;
        DELETE FROM switch.penne_tickets WHERE penne_id=OLD.penne_id AND baas_user_id=OLD.baas_user_id;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER penne_unlinked AFTER UPDATE OR DELETE ON switch.penne_links
    FOR EACH ROW EXECUTE FUNCTION switch.penne_unlink();

CREATE FUNCTION switch.penne_retire() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM switch.penne_notification_tokens WHERE penne_id=NEW.penne_id;
    DELETE FROM switch.penne_subscriptions WHERE penne_id=NEW.penne_id;
    DELETE FROM switch.penne_tickets WHERE penne_id=NEW.penne_id;
    DELETE FROM switch.penne_links WHERE penne_id=NEW.penne_id;
    RETURN NULL;
END $$;
CREATE TRIGGER penne_retired AFTER UPDATE OF revoked_at ON switch.penne_registrations
    FOR EACH ROW WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
    EXECUTE FUNCTION switch.penne_retire();
