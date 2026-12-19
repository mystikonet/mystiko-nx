-- this is some BUUUUUUULSHIT migrations
CREATE SCHEMA identity;
CREATE SCHEMA switch;
CREATE SCHEMA wiiu;

DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM public.accounts LIMIT 1) THEN
        RAISE EXCEPTION 'new db must be empty';
    END IF;
END $$;

ALTER TABLE public.accounts SET SCHEMA identity;
ALTER SEQUENCE public.account_pid_seq SET SCHEMA identity;
ALTER TABLE public.account_bans SET SCHEMA identity;

ALTER TABLE identity.accounts ADD COLUMN email_verified_at TIMESTAMPTZ;
ALTER TABLE identity.accounts ADD COLUMN updated_at TIMESTAMPTZ NOT NULL DEFAULT now();

CREATE TABLE switch.account_profiles (
    pid BIGINT PRIMARY KEY REFERENCES identity.accounts(pid) ON DELETE CASCADE,
    friend_code TEXT NOT NULL UNIQUE,
    mii_name TEXT NOT NULL DEFAULT '',
    profile JSONB NOT NULL DEFAULT '{}'::jsonb,
    is_guest BOOLEAN NOT NULL DEFAULT FALSE
);

ALTER TABLE identity.accounts DROP COLUMN friend_code;
ALTER TABLE identity.accounts DROP COLUMN mii_name;
ALTER TABLE identity.accounts DROP COLUMN profile;
ALTER TABLE identity.accounts DROP COLUMN is_guest;
ALTER TABLE identity.accounts DROP COLUMN email_verified;
ALTER TABLE identity.accounts ADD CONSTRAINT identity_username_format CHECK (username ~ '^[A-Za-z0-9_-]{3,16}$') NOT VALID;

ALTER TABLE identity.account_bans ADD COLUMN scope TEXT NOT NULL DEFAULT 'switch';
ALTER TABLE identity.account_bans ADD CONSTRAINT account_bans_scope_check CHECK (scope IN ('wiiu', 'switch', 'both'));

CREATE VIEW switch.accounts AS
SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password,
       COALESCE(p.friend_code, lpad(a.pid::text, 12, '0')) AS friend_code,
       a.email_verified_at IS NOT NULL AS email_verified,
       a.disabled, a.account_level,
       COALESCE(p.mii_name, '') AS mii_name,
       COALESCE(p.profile, '{}'::jsonb) AS profile,
       a.created_at, a.updated_at,
       COALESCE(p.is_guest, false) AS is_guest
FROM identity.accounts a LEFT JOIN switch.account_profiles p ON p.pid = a.pid;

CREATE VIEW switch.account_bans AS
SELECT pid, reason, created_at FROM identity.account_bans WHERE scope IN ('switch', 'both');

ALTER TABLE public.sessions SET SCHEMA switch;
ALTER TABLE public.friendships SET SCHEMA switch;
ALTER TABLE public.friend_requests SET SCHEMA switch;
ALTER TABLE public.tenants SET SCHEMA switch;
ALTER TABLE public.npln_tokens SET SCHEMA switch;
ALTER TABLE public.game_sessions SET SCHEMA switch;
ALTER TABLE public.game_session_members SET SCHEMA switch;
ALTER TABLE public.gamesync_documents SET SCHEMA switch;
ALTER TABLE public.game_session_tickets SET SCHEMA switch;
ALTER TABLE public.bcat_bundles SET SCHEMA switch;
ALTER TABLE public.console_profiles SET SCHEMA switch;
ALTER TABLE public.console_devices SET SCHEMA switch;
ALTER TABLE public.console_oauth_codes SET SCHEMA switch;
ALTER TABLE public.console_refresh_tokens SET SCHEMA switch;
ALTER TABLE public.console_pending_devices SET SCHEMA switch;
ALTER TABLE public.penne_links SET SCHEMA switch;
ALTER TABLE public.penne_device_accounts SET SCHEMA switch;
ALTER TABLE public.console_friend_favorites SET SCHEMA switch;
ALTER TABLE public.desktop_presence SET SCHEMA switch;
ALTER TABLE public.desktop_history SET SCHEMA switch;
ALTER TABLE public.desktop_invitations SET SCHEMA switch;
ALTER TABLE public.desktop_reports SET SCHEMA switch;
ALTER TABLE public.desktop_saves SET SCHEMA switch;
ALTER TABLE public.desktop_shader_bundles SET SCHEMA switch;
ALTER TABLE public.desktop_fest_logo SET SCHEMA switch;
ALTER TABLE public.penne_tickets SET SCHEMA switch;
ALTER TABLE public.console_presence SET SCHEMA switch;
ALTER TABLE public.console_play_histories SET SCHEMA switch;
ALTER TABLE public.moderation_audit SET SCHEMA switch;

CREATE SEQUENCE identity.pid_counter START WITH 2000;

CREATE FUNCTION identity.next_pid() RETURNS BIGINT LANGUAGE plpgsql AS $$
DECLARE candidate BIGINT;
BEGIN
    LOOP
        candidate := nextval('identity.pid_counter');
        IF candidate > 2147483647 THEN
            RAISE EXCEPTION 'pids cant be above 32 bit limit';
        END IF;
        IF NOT EXISTS (SELECT 1 FROM identity.accounts WHERE pid = candidate) THEN
            RETURN candidate;
        END IF;
    END LOOP;
END;
$$;

ALTER TABLE identity.accounts ALTER COLUMN pid SET DEFAULT identity.next_pid();