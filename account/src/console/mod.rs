// i'd like to apologise to anyone working on this file. i'm sorry.

use actix_web::{HttpRequest, HttpResponse, http::Method, post, web};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use bcrypt::{DEFAULT_COST, hash, verify};
use chrono::{DateTime, Duration, Utc};
use futures_util::StreamExt;
use rand::{TryRng, rngs::SysRng};
use rsa::{
    PrivateKey, PublicKey,
    pkcs1v15::{Signature, SigningKey, VerifyingKey},
    pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, LineEnding},
    signature::{SignatureEncoding, Signer, Verifier},
    traits::PublicKeyParts,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use std::{env, fs, io, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf, sync::Arc};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{Account, State, account_by_token, issue_session, requester};

pub(crate) mod routes;
pub(crate) use routes::baas::friend_detail::friend_detail;
pub(crate) use routes::baas::friend_request_detail::friend_request_detail;
pub(crate) use routes::baas::friend_requests::friend_requests;
pub(crate) use routes::baas::friends::friends;
pub(crate) use routes::baas::image_download::image_download;
pub(crate) use routes::baas::image_upload::image_upload;
pub(crate) use routes::baas::login::baas_login;
pub(crate) use routes::baas::lookup_users::lookup_users;
pub(crate) use routes::baas::register::baas_register;
pub(crate) use routes::baas::send_friend_request::send_friend_request;
pub(crate) use routes::baas::user::baas_user;
pub(crate) use routes::dispatch::route;
pub(crate) use routes::na::authorize::authorize;
pub(crate) use routes::na::profile::na_profile;
pub(crate) use routes::na::token::oauth_token;
pub(crate) use routes::penne::fro_stream::fro_stream;
pub(crate) use routes::v1::ryujinx::id_token::issue_ryujinx_id_token;

const BAAS_HOST: &str = "e0d67c509fb203858ebcb2fe3f88c2aa.baas.nintendo.com";
const NA_ISSUER: &str = "https://accounts.nintendo.com";
const BAAS_AUDIENCE: &str = "ed9e2f05d286f7b8";

#[derive(Deserialize)]
struct RyujinxTokenRequest {
    program_id: String,
    title_version: Option<String>,
}

#[derive(Clone)]
pub struct ConsoleState {
    key: Arc<PrivateKey>,
    na_kid: String,
    baas_id_kid: String,
    baas_access_kid: String,
    baas_app_kid: String,
    redirect_uris: Vec<String>,
    dauth_public_key: Option<Arc<PublicKey>>,
    npns_token: String,
    penne_hub: Arc<routes::penne::delivery::Hub>,
    presence_events: tokio::sync::broadcast::Sender<PresenceEvent>,
    instance_id: Uuid,
}

#[derive(Clone)]
struct PresenceEvent {
    user_id: String,
    presence: Value,
}

#[derive(Clone, FromRow)]
pub(crate) struct Identity {
    pid: i64,
    username: String,
    email: String,
    friend_code: String,
    na_id: String,
    pub(crate) baas_user_id: String,
    nickname: String,
    mii: String,
    play_log: String,
    nx_account: String,
    avatar_id: Option<String>,
    avatar_updated_at: Option<DateTime<Utc>>,
}

fn random_token(size: usize) -> String {
    let mut bytes = vec![0_u8; size];
    let _ = SysRng.try_fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn random_alphanumeric_token(size: usize) -> io::Result<String> {
    const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut result = String::with_capacity(size);
    let mut bytes = [0_u8; 64];
    while result.len() < size {
        SysRng.try_fill_bytes(&mut bytes).map_err(|_| io::Error::other("system RNG unavailable??"))?;
        for &byte in &bytes {
            if byte < 248 {
                result.push(ALPHABET[(byte % 62) as usize] as char);
                if result.len() == size {
                    break;
                }
            }
        }
    }
    Ok(result)
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn load_key(path: PathBuf) -> io::Result<PrivateKey> {
    if path.exists() {
        return PrivateKey::from_pkcs8_pem(&fs::read_to_string(path)?).map_err(io::Error::other);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let key = PrivateKey::new(&mut SysRng, 2048).map_err(io::Error::other)?;
    let pem = key.to_pkcs8_pem(LineEnding::LF).map_err(io::Error::other)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(pem.as_bytes())?;
    Ok(key)
}

impl ConsoleState {
    pub(crate) fn broadcast_presence(&self, user_id: String, presence: Value) -> usize {
        self.presence_events
            .send(PresenceEvent { user_id, presence })
            .unwrap_or(0)
    }

    pub(crate) async fn publish_presence(
        &self,
        db: &PgPool,
        user_id: String,
        presence: Value,
    ) -> sqlx::Result<usize> {
        let effective = match identity_by_baas(db, &user_id).await {
            Ok(Some(identity)) => match friend_presence(db, &identity).await {
                Ok(Some(current)) => current,
                Ok(None) => presence,
                Err(err) => {
                    eprintln!("presence lookup failed user={user_id}: {err}");
                    presence
                }
            },
            Ok(None) => presence,
            Err(err) => {
                eprintln!("presence identity lookup failed user={user_id}: {err}");
                presence
            }
        };
        let receivers = self.broadcast_presence(user_id.clone(), effective);
        sqlx::query("SELECT pg_notify('mystiko_presence', $1)")
            .bind(format!("{}:{user_id}", self.instance_id))
            .execute(db)
            .await?;
        Ok(receivers)
    }

    pub(crate) fn start_presence_tasks(&self, db: PgPool) {
        let console = self.clone();
        let maintenance = self.clone();
        let maintenance_db = db.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
            loop {
                interval.tick().await;
                if let Err(err) = sqlx::query(
                    "UPDATE npln_presences SET playing=false WHERE playing AND expires_at<=now()",
                )
                .execute(&maintenance_db)
                .await
                {
                    eprintln!("expired NPLN presence scan failed: {err}");
                }
                let expired_desktop: sqlx::Result<Vec<(i64, DateTime<Utc>)>> = sqlx::query_as(
                    "UPDATE desktop_presence SET status = 0, app_id = '', app_detail = '', app_field = ''::bytea, updated_at = now(), expires_at = now() + interval '90 seconds' WHERE status > 0 AND expires_at <= now() RETURNING pid, updated_at",
                )
                .fetch_all(&maintenance_db)
                .await;
                match expired_desktop {
                    Ok(rows) => {
                        for (pid, updated_at) in rows {
                            match identity(&maintenance_db, pid).await {
                                Ok(Some(account)) => {
                                    let user_id = account.baas_user_id;
                                    let presence = desktop_presence_value(&user_id, 0, "", &[], updated_at);
                                    if let Err(err) = maintenance.publish_presence(&maintenance_db, user_id, presence).await {
                                        eprintln!("expired desktop presence notification failed pid={pid}: {err}");
                                    }
                                }
                                Ok(None) => {}
                                Err(err) => eprintln!("expired desktop presence identity failed pid={pid}: {err}"),
                            }
                        }
                    }
                    Err(err) => eprintln!("expired desktop presence scan failed: {err}"),
                }
                let expired_console: sqlx::Result<Vec<(String, Value, DateTime<Utc>)>> = sqlx::query_as(
                    "UPDATE console_presence SET state = 'OFFLINE', logout_at = now(), updated_at = now(), expires_at = now() + interval '90 seconds' WHERE state <> 'OFFLINE' AND expires_at <= now() RETURNING baas_user_id, extras, updated_at",
                )
                .fetch_all(&maintenance_db)
                .await;
                match expired_console {
                    Ok(rows) => {
                        for (user_id, extras, updated_at) in rows {
                            let presence = json!({
                                "userId":user_id,"state":"OFFLINE","extras":extras,"pf":1,
                                "updatedAt":updated_at.timestamp(),"logoutAt":updated_at.timestamp()
                            });
                            if let Err(err) = maintenance.publish_presence(&maintenance_db, user_id.clone(), presence).await {
                                eprintln!("expired console presence notification failed user={user_id}: {err}");
                            }
                        }
                    }
                    Err(err) => eprintln!("expired console presence scan failed: {err}"),
                }
            }
        });
        tokio::spawn(async move {
            loop {
                let mut listener = match sqlx::postgres::PgListener::connect_with(&db).await {
                    Ok(listener) => listener,
                    Err(err) => {
                        eprintln!("presence listener connect failed: {err}");
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        continue;
                    }
                };
                if let Err(err) = listener.listen("mystiko_presence").await {
                    eprintln!("presence listener subscribe failed: {err}");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }
                loop {
                    let notice = match listener.recv().await {
                        Ok(notice) => notice,
                        Err(err) => {
                            eprintln!("presence listener receive failed: {err}");
                            break;
                        }
                    };
                    let Some((origin, user_id)) = notice.payload().split_once(':') else {
                        continue;
                    };
                    if origin == console.instance_id.to_string() {
                        continue;
                    }
                    let lookup = if origin == "npln" {
                        let Ok(pid) = user_id.parse::<i64>() else {
                            continue;
                        };
                        identity(&db, pid).await
                    } else {
                        identity_by_baas(&db, user_id).await
                    };
                    let other = match lookup {
                        Ok(Some(other)) => other,
                        Ok(None) => continue,
                        Err(err) => {
                            eprintln!("presence listener identity lookup failed: {err}");
                            continue;
                        }
                    };
                    let user_id = &other.baas_user_id;
                    let presence = match friend_presence(&db, &other).await {
                        Ok(Some(presence)) => presence,
                        Ok(None) => json!({
                            "userId":user_id,"state":"OFFLINE","pf":1,
                            "updatedAt":Utc::now().timestamp(),"logoutAt":Utc::now().timestamp(),
                            "extras":{"self":{},"favoriteFriends":{},"friends":{},"foaf":{},"everyone":{}}
                        }),
                        Err(err) => {
                            eprintln!("presence listener lookup failed user={user_id}: {err}");
                            continue;
                        }
                    };
                    console.broadcast_presence(user_id.to_owned(), presence);
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
    }

    /// create a new ConsoleState
    pub fn new() -> io::Result<Self> {
        let path = env::var("MYSTIKO_BAAS_SIGNING_KEY_FILE")
            .unwrap_or_else(|_| "./data/baas_signing.pem".to_owned());
        let key = load_key(PathBuf::from(path))?;
        let key_bytes = key.to_pkcs8_der().map_err(io::Error::other)?;
        let token_hash = Sha256::digest([key_bytes.as_bytes(), b"|npns-device-token"].concat());
        let dauth_public_key = env::var("MYSTIKO_DAUTH_PUBLIC_KEY_FILE")
            .or_else(|_| env::var("MYSTIKO_SCSI_PUBLIC_KEY_FILE"))
            .ok()
            .map(|path| {
                let pem = fs::read_to_string(path)?;
                PublicKey::from_public_key_pem(&pem).map_err(io::Error::other)
            })
            .transpose()?
            .map(Arc::new);
        Ok(Self {
            key: Arc::new(key),
            na_kid: env::var("MYSTIKO_NA_KID").unwrap_or_else(|_| "mystiko-na-1".to_owned()),
            baas_id_kid: env::var("MYSTIKO_BAAS_ID_KID")
                .unwrap_or_else(|_| "mystiko-baas-id-1".to_owned()),
            baas_access_kid: env::var("MYSTIKO_BAAS_ACCESS_KID")
                .unwrap_or_else(|_| "mystiko-baas-access-1".to_owned()),
            baas_app_kid: env::var("MYSTIKO_BAAS_KID")
                .unwrap_or_else(|_| "mystiko-baas-1".to_owned()),
            redirect_uris: env::var("MYSTIKO_NA_REDIRECT_URIS")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect(),
            dauth_public_key,
            npns_token: format!("0009{}", hex::encode(&token_hash[..16])),
            penne_hub: Arc::default(),
            presence_events: tokio::sync::broadcast::channel(128).0,
            instance_id: Uuid::new_v4(),
        })
    }

    /// sign token (i think)
    fn sign(&self, kid: &str, jku: &str, payload: Value) -> String {
        let header = json!({"alg":"RS256","typ":"JWT","kid":kid,"jku":jku});
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let signature = SigningKey::<Sha256>::new((*self.key).clone()).sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    /// verify signature of token
    fn verify(&self, token: &str, issuer: &str) -> Option<Value> {
        let mut parts = token.split('.');
        let header = parts.next()?;
        let payload = parts.next()?;
        let signature = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let header_json: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).ok()?).ok()?;
        if header_json.get("alg")?.as_str()? != "RS256" {
            return None;
        }
        let signature =
            Signature::try_from(URL_SAFE_NO_PAD.decode(signature).ok()?.as_slice()).ok()?;
        VerifyingKey::<Sha256>::new(self.key.to_public_key())
            .verify(format!("{header}.{payload}").as_bytes(), &signature)
            .ok()?;
        let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        if claims.get("iss")?.as_str()? != issuer
            || claims.get("exp")?.as_i64()? <= Utc::now().timestamp()
        {
            return None;
        }
        Some(claims)
    }

    /// verify dauth token
    fn verify_dauth_device(&self, token: &str) -> Option<Value> {
        let public_key = self.dauth_public_key.as_ref()?;
        let mut parts = token.split('.');
        let header = parts.next()?;
        let payload = parts.next()?;
        let signature = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let header_json: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).ok()?).ok()?;
        if header_json.get("alg")?.as_str()? != "RS256"
            || header_json.get("kid")?.as_str()? != "mystiko-device-1"
        {
            return None;
        }
        let signature =
            Signature::try_from(URL_SAFE_NO_PAD.decode(signature).ok()?.as_slice()).ok()?;
        VerifyingKey::<Sha256>::new((**public_key).clone())
            .verify(format!("{header}.{payload}").as_bytes(), &signature)
            .ok()?;
        let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        if claims.get("iss")?.as_str()? != "dauth-lp1.ndas.srv.nintendo.net"
            || claims.get("exp")?.as_i64()? <= Utc::now().timestamp()
            || claims.get("sub")?.as_str()?.is_empty()
        {
            return None;
        }
        Some(claims)
    }

    fn jwks(&self) -> Value {
        let public = self.key.to_public_key();
        let n = URL_SAFE_NO_PAD.encode(public.n().to_be_bytes());
        let e = URL_SAFE_NO_PAD.encode(public.e().to_be_bytes());
        json!({"keys":[
            {"kty":"RSA","use":"sig","alg":"RS256","kid":self.na_kid,"n":n,"e":e},
            {"kty":"RSA","use":"sig","alg":"RS256","kid":self.baas_id_kid,"n":n,"e":e},
            {"kty":"RSA","use":"sig","alg":"RS256","kid":self.baas_access_kid,"n":n,"e":e},
            {"kty":"RSA","use":"sig","alg":"RS256","kid":self.baas_app_kid,"n":n,"e":e}
        ]})
    }
}

fn json_error(status: actix_web::http::StatusCode, message: &str) -> HttpResponse {
    HttpResponse::build(status).json(json!({"error":message}))
}

fn host(request: &HttpRequest) -> String {
    request
        .connection_info()
        .host()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

// this is really stupid but it works
fn matches_host(host: &str, name: &str) -> bool {
    if name == "conntest.nintendowifi.net" && host == "conntest.mystiko.ink" {
        return true;
    }
    host == name
        || host
            == name
                .replace("nintendo.net", "mystiko.ink")
                .replace("nintendo.com", "mystiko.ink")
}

// known redirects for api auth
fn known_na_redirect(client_id: &str, redirect_uri: &str) -> bool {
    matches!(
        (client_id, redirect_uri),
        ("6ffd70c434d303c8", "nintendo://account.nx.sys")
            | ("e56201e414c97a10", "nintendo://shop.nx.sys")
            | ("57d3dbaa12cb06a9", "nintendo://friends.nx.sys")
            | ("48d6d1f020427ad7", "nintendo://e-license.nx.sys")
            | ("f4e5f2f3e022208b", "nintendo://lhub.nx.sys")
    )
}

// stripping the "MY-" prefix because i mistakenly thought it was needed
fn switch_friend_code(code: &str) -> String {
    let digits = code.strip_prefix("MY-").unwrap_or(code);
    if digits.len() == 12 && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{}-{}-{}", &digits[..4], &digits[4..8], &digits[8..])
    } else {
        code.to_owned()
    }
}

fn form(body: &[u8]) -> std::collections::HashMap<String, String> {
    serde_urlencoded::from_bytes(body).unwrap_or_default()
}

fn value<'a>(form: &'a std::collections::HashMap<String, String>, key: &str) -> &'a str {
    form.get(key).map(String::as_str).unwrap_or_default()
}

fn bearer(request: &HttpRequest) -> Option<&str> {
    request
        .headers()
        .get("Authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

// weirdest header name of all time
fn device_bearer(request: &HttpRequest) -> Option<&str> {
    bearer(request).or_else(|| {
        request
            .headers()
            .get("X-DeviceAuthorization")?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")
    })
}

// iiii don't know why i put this in a wrapper function. but hey, it works.
fn penne_connection_params() -> Value {
    json!({
        "awake":{"count":2,"disable":false,"idle":60,"interval":10},
        "ignore_rst":true,
        "retry_count":2,
        "rtt_max":300,
        "sleep":{"count":1440,"disable":true,"idle":60,"interval":10},
        "wait_sec":3600,
        "wowl_timeout":410
    })
}

fn vermillion_device_id(console: &ConsoleState, request: &HttpRequest) -> String {
    let subject = device_bearer(request)
        .and_then(|token| console.verify_dauth_device(token))
        .and_then(|claims| claims.get("sub").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| console.npns_token.clone());
    for nonce in 0_u32.. {
        let digest = Sha256::digest(format!("vermillion:{subject}:{nonce}").as_bytes());
        let encoded = STANDARD.encode(&digest[..16]);
        if !encoded.contains('/') && !encoded.contains('+') {
            return encoded;
        }
    }
    unreachable!()
}

pub(crate) async fn identity(db: &PgPool, pid: i64) -> sqlx::Result<Option<Identity>> {
    let created_profile = crate::ensure_switch_profile(db, pid).await?;
    let new_profile = created_profile.is_some();
    let (nickname, mii): (String, Option<String>) = sqlx::query_as(
        "SELECT mii_name, profile->>'mii' FROM switch.account_profiles WHERE pid = $1",
    )
    .bind(pid)
    .fetch_one(db)
    .await?;
    sqlx::query("INSERT INTO console_profiles (pid, na_id, baas_user_id, nickname, mii) VALUES ($1, lpad(to_hex($1::bigint), 16, '0'), lpad(to_hex($1::bigint + 1152921504606846976), 16, '0'), $2, $3) ON CONFLICT (pid) DO UPDATE SET nickname = CASE WHEN console_profiles.nickname = '' THEN EXCLUDED.nickname ELSE console_profiles.nickname END, mii = CASE WHEN console_profiles.mii = '' THEN EXCLUDED.mii ELSE console_profiles.mii END WHERE $4 AND ((console_profiles.nickname = '' AND EXCLUDED.nickname <> '') OR (console_profiles.mii = '' AND EXCLUDED.mii <> ''))")
        .bind(pid).bind(nickname).bind(mii.unwrap_or_default()).bind(new_profile).execute(db).await?;
    sqlx::query_as::<_, Identity>("SELECT a.pid, a.username, a.email, a.friend_code, p.na_id, p.baas_user_id, p.nickname, p.mii, p.play_log, p.nx_account, p.avatar_id, p.avatar_updated_at FROM accounts a JOIN console_profiles p ON p.pid = a.pid WHERE a.pid = $1 AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)")
        .bind(pid).fetch_optional(db).await
}

async fn identity_by_na(db: &PgPool, na_id: &str) -> sqlx::Result<Option<Identity>> {
    let pid: Option<i64> = sqlx::query_scalar("SELECT pid FROM console_profiles WHERE na_id = $1")
        .bind(na_id)
        .fetch_optional(db)
        .await?;
    match pid {
        Some(pid) => identity(db, pid).await,
        None => Ok(None),
    }
}

async fn identity_by_baas(db: &PgPool, baas_id: &str) -> sqlx::Result<Option<Identity>> {
    let pid: Option<i64> =
        sqlx::query_scalar("SELECT pid FROM console_profiles WHERE baas_user_id = $1")
            .bind(baas_id)
            .fetch_optional(db)
            .await?;
    match pid {
        Some(pid) => identity(db, pid).await,
        None => Ok(None),
    }
}

async fn baas_device_matches(db: &PgPool, user_id: &str, device_id: &str) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM console_devices d JOIN console_profiles p ON p.pid = d.pid WHERE d.id = $1 AND p.baas_user_id = $2 UNION ALL SELECT 1 FROM console_pending_devices WHERE id = $1 AND baas_user_id = $2)",
    )
    .bind(device_id)
    .bind(user_id)
    .fetch_one(db)
    .await
    .unwrap_or(false)
}

fn baas_issuer() -> String {
    format!("https://{BAAS_HOST}")
}

// ryujinx is incredibly annoying with this, but i tried my best.
pub(crate) async fn account_from_nex_token(
    db: &PgPool,
    console: &ConsoleState,
    token: &str,
) -> sqlx::Result<Option<Account>> {
    if token.starts_with("mys1.") {
        eprintln!("NEX validation received a desktop session token");
        return account_by_token(db, token).await;
    }
    let Some(claims) = console.verify(token, &baas_issuer()) else {
        eprintln!("NEX ID token signature, issuer, or expiry verification failed");
        return Ok(None);
    };
    if claims.get("aud").and_then(Value::as_str) != Some(BAAS_AUDIENCE)
        || claims.get("typ").and_then(Value::as_str) != Some("id_token")
    {
        eprintln!("NEX ID token has an unexpected audience or type");
        return Ok(None);
    }
    if let Some(session) = claims.get("nnex").and_then(Value::as_str) {
        let account = account_by_token(db, session).await?;
        eprintln!(
            "NEX ID token desktop session lookup found={}",
            account.is_some()
        );
        return Ok(account);
    }
    let Some(user_id) = claims.get("sub").and_then(Value::as_str) else {
        eprintln!("NEX ID token is missing its subject");
        return Ok(None);
    };
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a JOIN console_profiles p ON p.pid = a.pid WHERE p.baas_user_id = $1 AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    eprintln!("NEX ID token account lookup found={}", account.is_some());
    Ok(account)
}

// help me.
fn baas_token(console: &ConsoleState, identity: &Identity, did: &str, kind: &str) -> String {
    baas_token_for_user(console, &identity.baas_user_id, did, kind)
}

fn baas_token_for_user(console: &ConsoleState, user_id: &str, did: &str, kind: &str) -> String {
    let now = Utc::now().timestamp();
    let issuer = baas_issuer();
    let (kid, path, mut claims) = if kind == "id_token" {
        (
            &console.baas_id_kid,
            "/1.0.0/certificates",
            json!({"typ":"id_token"}),
        )
    } else {
        (
            &console.baas_access_kid,
            "/1.0.0/internal_certificates",
            json!({"typ":"token","bs:grt":2,"bs:sts":[10415858080830506_i64,272640,9,0,0,19316357715722240_i64,16]}),
        )
    };
    claims["iss"] = json!(issuer);
    claims["aud"] = json!(BAAS_AUDIENCE);
    claims["sub"] = json!(user_id);
    claims["bs:did"] = json!(did);
    claims["iat"] = json!(now - 600);
    claims["exp"] = json!(now + 10800);
    claims["jti"] = json!(Uuid::new_v4());
    console.sign(kid, &format!("{issuer}{path}"), claims)
}

// we basically issue a fake token for ryujinx users who login with the `desktop` APIs
fn ryujinx_token(
    console: &ConsoleState,
    session: &str,
    program_id: u64,
    title_version: &str,
) -> String {
    let mut subject = [0_u8; 16];
    let mut device = [0_u8; 16];
    let mut device_account = [0_u8; 16];
    let _ = SysRng.try_fill_bytes(&mut subject);
    let _ = SysRng.try_fill_bytes(&mut device);
    let _ = SysRng.try_fill_bytes(&mut device_account);
    let now = Utc::now().timestamp();
    let issuer = baas_issuer();
    let certificates_url = format!("{issuer}/1.0.0/certificates");
    let mut claims = json!({
        "iss": issuer,
        "aud": BAAS_AUDIENCE,
        "jku": certificates_url,
        "sub": hex::encode(subject),
        "typ": "id_token",
        "iat": now,
        "exp": now + 10800,
        "jti": Uuid::new_v4(),
        "di": hex::encode(device),
        "sn": "XAW10000000000",
        "bs:did": hex::encode(device_account),
        "hm": true,
        "nnex": session,
    });
    if !title_version.is_empty() {
        claims["tv"] = json!(title_version);
    }
    if program_id == 0x0100_A3D0_08C5_C000 {
        claims["app_id"] = json!(format!("{program_id:016X}"));
    }
    console.sign(&console.baas_id_kid, &certificates_url, claims)
}

fn na_token(console: &ConsoleState, identity: &Identity, audience: &str, kind: &str) -> String {
    let now = Utc::now().timestamp();
    console.sign(
        &console.na_kid,
        &format!("{NA_ISSUER}/1.0.0/certificates"),
        json!({
            "iss":NA_ISSUER,"aud":audience,"sub":identity.na_id,"typ":kind,
            "iat":now-600,"exp":now+900,"jti":Uuid::new_v4()
        }),
    )
}

fn user_object(identity: &Identity, did: &str) -> Value {
    let nickname = if identity.nickname.is_empty() {
        &identity.username
    } else {
        &identity.nickname
    };
    let now = Utc::now().timestamp();
    let image = identity.avatar_id.as_deref().unwrap_or("default");
    let etag = format!(
        "\"{}\"",
        hex::encode(
            &Sha256::digest(format!("{}|{}|{}", nickname, identity.nx_account, image).as_bytes())
                [..8]
        )
    );
    let mut user = json!({
        "id":identity.baas_user_id,"etag":etag,"nickname":nickname,"country":"","birthday":"0000-00-00",
        "thumbnailUrl":format!("https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.mystiko.ink/1/{image}"),
        "thumbnail2Url":format!("https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.mystiko.ink/2/{image}"),
        "deviceAccounts":[{"id":did}],
        "links":{"nintendoAccount":{"id":identity.na_id,"createdAt":now,"updatedAt":now},"friendCode":{"id":switch_friend_code(&identity.friend_code),"regenerable":true,"createdAt":now,"updatedAt":now}},
        "permissions":{"personalAnalytics":true,"personalNotification":true,"friendRequestReception":true,"friends":"EVERYONE","presence":"FRIENDS"},
        "extras":{"self":{"nxAccount":identity.nx_account,"playLog":identity.play_log,"mii":identity.mii},"friends":{"playLog":identity.play_log,"isChatInvitable":true,"isChatActivated":true},"favoriteFriends":{},"foaf":{},"everyone":{"playLog":identity.play_log}},
        "nicknameUpdatedAt":now,"friendsUpdatedAt":now,"createdAt":now,"updatedAt":now,"deleted":false
    });
    if let Some(updated_at) = identity.avatar_updated_at {
        user["thumbnailUploadedAt"] = json!(updated_at.timestamp());
    }
    user
}

fn pending_user_object(baas_user_id: &str, did: &str, password: &str) -> Value {
    let now = Utc::now().timestamp();
    json!({
        "id":baas_user_id,"etag":format!("\"{did}\""),"nickname":"","country":"","birthday":"0000-00-00",
        "thumbnailUrl":format!("https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.mystiko.ink/1/default"),
        "thumbnail2Url":format!("https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.mystiko.ink/2/default"),
        "deviceAccounts":[{"id":did,"password":password}],
        "links":{},
        "permissions":{"personalAnalytics":true,"personalNotification":true,"friendRequestReception":true,"friends":"EVERYONE","presence":"FRIENDS","presenceUpdatedAt":now,"personalAnalyticsUpdatedAt":now,"personalNotificationUpdatedAt":now},
        "extras":{"self":{},"favoriteFriends":{},"friends":{},"foaf":{},"everyone":{}},
        "deleted":false,"blocksUpdatedAt":now,"friendsUpdatedAt":now,"createdAt":now,"updatedAt":now
    })
}

fn baas_login_response(console: &ConsoleState, identity: &Identity, did: &str) -> HttpResponse {
    HttpResponse::Ok().json(json!({
        "accessToken":baas_token(console,identity,did,"token"),
        "idToken":baas_token(console,identity,did,"id_token"),
        "expiresIn":10800,"tokenType":"Bearer","user":user_object(identity,did)
    }))
}

fn pending_login_response(console: &ConsoleState, baas_user_id: &str, did: &str) -> HttpResponse {
    let mut user = pending_user_object(baas_user_id, did, "");
    user["deviceAccounts"] = json!([{"id":did}]);
    HttpResponse::Ok().json(json!({
        "accessToken":baas_token_for_user(console,baas_user_id,did,"token"),
        "idToken":baas_token_for_user(console,baas_user_id,did,"id_token"),
        "expiresIn":10800,"tokenType":"Bearer","user":user
    }))
}

async fn device_identity(db: &PgPool, did: &str, password: &str) -> Option<Identity> {
    let result: Option<(i64, String)> =
        sqlx::query_as("SELECT pid, password_hash FROM console_devices WHERE id = $1")
            .bind(did)
            .fetch_optional(db)
            .await
            .ok()?;
    let (pid, password_hash) = result?;
    let password = password.to_owned();
    let valid = web::block(move || verify(password, &password_hash))
        .await
        .ok()?
        .ok()?;
    if !valid {
        return None;
    }
    identity(db, pid).await.ok()?
}

async fn pending_device_user_id(db: &PgPool, did: &str, password: &str) -> Option<String> {
    let (password_hash, user_id): (String, String) = sqlx::query_as(
        "SELECT password_hash,baas_user_id FROM console_pending_devices WHERE id = $1",
    )
    .bind(did)
    .fetch_optional(db)
    .await
    .ok()??;
    let password = password.to_owned();
    let valid = web::block(move || verify(password, &password_hash))
        .await
        .ok()?
        .ok()?;
    valid.then_some(user_id)
}

async fn baas_identity(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
) -> Option<Identity> {
    let claims = console.verify(bearer(request)?, &baas_issuer())?;
    if claims.get("typ")?.as_str()? != "token" || claims.get("aud")?.as_str()? != BAAS_AUDIENCE {
        return None;
    }
    identity_by_baas(db, claims.get("sub")?.as_str()?)
        .await
        .ok()?
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/*
    this is... a horrible way to do this.
    we should load the html file from an external file, or bake it into compilation, or a separate server entirely if we're feeling crazy.
    i'm just hardcoding it into here right now because i'm still researching the servers, and ryujinx doesn't use this anyways sooo
    i'm sure its fine
*/
fn login_page(fields: &std::collections::HashMap<String, String>, error: &str) -> HttpResponse {
    let mut hidden = String::new();
    for key in [
        "client_id",
        "redirect_uri",
        "state",
        "nonce",
        "response_type",
        "scope",
        "prompt",
    ] {
        hidden.push_str(&format!(
            "<input type=\"hidden\" name=\"{key}\" value=\"{}\">",
            escape_html(value(fields, key))
        ));
    }
    let message = if error.is_empty() {
        String::new()
    } else {
        format!("<p class=\"err\" role=\"alert\">{}</p>", escape_html(error))
    };
    let mut page = String::from(
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,minimum-scale=1,user-scalable=no,viewport-fit=cover">
<title>Mystiko Network</title><style>
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
html,body{height:100%;margin:0;padding:0;overflow:hidden;-webkit-text-size-adjust:100%;text-size-adjust:100%}
body{position:fixed;inset:0;display:flex;align-items:center;justify-content:center;
font-family:system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;
background:linear-gradient(135deg,#15162b,#1f2a4d);color:#fff;overscroll-behavior:none;touch-action:manipulation}
.card{background:#1b1d36;padding:44px 48px;border-radius:24px;width:600px;max-width:88vw;
box-shadow:0 20px 64px #000a;text-align:center}
h1{margin:0 0 8px;font-size:38px;font-weight:800;letter-spacing:.3px}
.sub{margin:0 0 34px;color:#9aa4c4;font-size:19px}
input{display:block;width:100%;padding:22px 24px;margin:14px 0;border-radius:16px;
border:2px solid #3a3f63;background:#10122a;color:#fff;font-size:24px}
input:focus{outline:none;border-color:#00c3e3;background:#131634}
button{display:block;width:100%;padding:24px;margin-top:26px;border:0;border-radius:16px;
background:#e60012;color:#fff;font-size:26px;font-weight:800}
button:active{background:#b8000e}
.err{background:#5a1620;color:#ffb3bd;padding:16px;border-radius:14px;font-size:19px;margin:0 0 18px}
</style></head><body><form class="card" method="POST" action="/connect/1.0.0/authorize">
<h1>Mystiko Network</h1><p class="sub">Sign in to your Mystiko account</p>"#,
    );
    page.push_str(&message);
    page.push_str(&hidden);
    page.push_str(
        r#"
<input name="login" placeholder="Username or email" autocomplete="username" required autofocus>
<input name="password" type="password" placeholder="Password" autocomplete="current-password" required>
<button type="submit">Sign in</button></form></body></html>"#,
    );
    HttpResponse::Ok()
        .content_type("text/html; charset=utf-8")
        .body(page)
}

fn friend_request_id(sender: &Identity, recipient: &Identity) -> String {
    hex::encode(
        &Sha256::digest(
            format!(
                "{}|{}|friend-request",
                sender.baas_user_id, recipient.baas_user_id
            )
            .as_bytes(),
        )[..8],
    )
}

fn friend_request_object(
    sender: &Identity,
    recipient: &Identity,
    created_at: DateTime<Utc>,
    state: &str,
) -> Value {
    let id = friend_request_id(sender, recipient);
    let created = created_at.timestamp();
    json!({"id":id,"senderId":sender.baas_user_id,"receiverId":recipient.baas_user_id,
        "sender":user_object(sender,&sender.baas_user_id),"receiver":user_object(recipient,&recipient.baas_user_id),
        "state":state,"channels":["FRIEND_CODE"],"extras":{"sender":{},"receiver":{},"senderAndReceiver":{}},
        "etag":format!("\"{id}\""),"createdAt":created,"updatedAt":created,"expiresAt":created+180*86400})
}

fn friend_object(
    caller: &Identity,
    other: &Identity,
    created_at: DateTime<Utc>,
    favorite: bool,
    online_notification: bool,
    presence: Option<Value>,
) -> Value {
    let mut friend = user_object(other, &other.baas_user_id);
    friend["presence"] = presence.unwrap_or_else(|| {
        json!({
            "state":"OFFLINE",
            "extras":{"self":{},"favoriteFriends":{},"friends":{},"foaf":{},"everyone":{}},
            "updatedAt":created_at.timestamp(),"logoutAt":0
        })
    });
    let etag = hex::encode(
        &Sha256::digest(format!("{}|{}", caller.baas_user_id, other.baas_user_id).as_bytes())[..8],
    );
    json!({
        "userId":caller.baas_user_id,"friendId":other.baas_user_id,"friend":friend,
        "extras":{"self":{"read":1,"isConfirmed":true},"favoriteFriends":{},"friends":{},"foaf":{},"everyone":{}},
        "etag":format!("\"{etag}\""),"createdAt":created_at.timestamp(),
        "updatedAt":created_at.timestamp(),
        "channels":{"FRIEND_CODE":{"authorizedAt":created_at.timestamp()}},
        "isFavorite":favorite,"onlineNotification":online_notification,"friendNote":""
    })
}

pub(crate) fn app_field_to_json(data: &[u8]) -> String {
    let mut fields = serde_json::Map::new();
    let mut values = data
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty());
    while let (Some(key), Some(value)) = (values.next(), values.next()) {
        let (Ok(key), Ok(value)) = (std::str::from_utf8(key), std::str::from_utf8(value)) else {
            return "{}".to_owned();
        };
        fields.insert(key.to_owned(), json!(value));
    }
    Value::Object(fields).to_string()
}

pub(crate) fn app_field_from_json(data: &str) -> Vec<u8> {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(data) else {
        return Vec::new();
    };
    let mut output = Vec::new();
    for (key, value) in fields {
        let Some(value) = value.as_str() else {
            continue;
        };
        if key.contains('\0') || value.contains('\0') {
            continue;
        }
        output.extend_from_slice(key.as_bytes());
        output.push(0);
        output.extend_from_slice(value.as_bytes());
        output.push(0);
    }
    output
}

pub(crate) fn desktop_presence_value(
    user_id: &str,
    status: i32,
    app_id: &str,
    app_field: &[u8],
    updated_at: DateTime<Utc>,
) -> Value {
    let app_id = if status > 0 {
        app_id.to_ascii_lowercase()
    } else {
        String::new()
    };
    let group_id = if app_id == "0100f8f0000a2000" {
        "01003c700009c000"
    } else {
        app_id.as_str()
    };
    let friends = if app_id.is_empty() {
        json!({})
    } else {
        json!({
            "appInfo:appId":app_id,"appInfo:acdIndex":0,
            "appInfo:presenceGroupId":group_id,"appField":app_field_to_json(app_field)
        })
    };
    json!({
        "userId":user_id,
        "state":if status > 0 { "ONLINE" } else { "OFFLINE" },
        "pf":1,"updatedAt":updated_at.timestamp(),
        "logoutAt":if status > 0 { 0 } else { updated_at.timestamp() },
        "extras":{"self":{},"favoriteFriends":{},"friends":friends,"foaf":{},"everyone":{}}
    })
}

pub(crate) fn console_presence_status(state: &str, extras: &Value) -> i32 {
    if state == "PLAYING" {
        2
    } else if state == "ONLINE" {
        if extras
            .pointer("/friends/appInfo:appId")
            .and_then(Value::as_str)
            .is_some_and(|app_id| !app_id.is_empty())
        {
            2
        } else {
            1
        }
    } else {
        0
    }
}

pub(crate) fn use_npln_presence(
    game: &str,
    started: DateTime<Utc>,
    current: Option<(&str, DateTime<Utc>)>,
) -> bool {
    current.is_none_or(|(app, at)| {
        app.is_empty() || (!app.eq_ignore_ascii_case(game) && at < started)
    })
}

async fn friend_presence(db: &PgPool, other: &Identity) -> sqlx::Result<Option<Value>> {
    let row: Option<(String, Value, DateTime<Utc>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT state, extras, updated_at, logout_at FROM console_presence WHERE baas_user_id = $1 AND expires_at > now()",
    )
    .bind(&other.baas_user_id)
    .fetch_optional(db)
    .await?;
    let desktop: Option<(i32, String, Vec<u8>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT status, app_id, app_field, updated_at FROM desktop_presence WHERE pid = $1 AND expires_at > now()",
    )
    .bind(other.pid)
    .fetch_optional(db)
    .await?;
    let prefer_desktop = match (&row, &desktop) {
        (Some((state, extras, console_at, _)), Some((status, _, _, desktop_at))) => {
            let console_status = console_presence_status(state, extras);
            desktop_at > console_at || (desktop_at == console_at && *status > console_status)
        }
        _ => false,
    };
    let game: Option<(String, DateTime<Utc>)> =
        sqlx::query_as("SELECT app_id,updated_at FROM npln_playing WHERE pid=$1")
                .bind(other.pid)
                .fetch_optional(db)
                .await?;
    if let Some((app_id, started)) = game {
        let current = if prefer_desktop || row.is_none() {
            desktop.as_ref().and_then(|(status, app, _, at)| {
                (*status > 0).then_some((app.as_str(), *at))
            })
        } else {
            row.as_ref().and_then(|(state, extras, at, _)| {
                if console_presence_status(state, extras) == 0 {
                    return None;
                }
                Some((extras.pointer("/friends/appInfo:appId")?.as_str()?, *at))
            })
        };
        if use_npln_presence(&app_id, started, current) {
            return Ok(Some(desktop_presence_value(
                &other.baas_user_id, 2, &app_id, &[], started,
            )));
        }
    }
    match (row, desktop) {
        (Some((_, _, _, _)), Some((status, app_id, app_field, desktop_at)))
            if prefer_desktop =>
        {
            eprintln!(
                "console-friend-presence resolved friend_pid={} user={} source=desktop status={} app_id={} updated_at={}",
                other.pid,
                other.baas_user_id,
                status,
                app_id,
                desktop_at.timestamp()
            );
            Ok(Some(desktop_presence_value(
                &other.baas_user_id,
                status,
                &app_id,
                &app_field,
                desktop_at,
            )))
        }
        (Some((state, extras, updated_at, logout_at)), _) => {
            eprintln!(
                "console-friend-presence resolved friend_pid={} user={} source=penne state={} app_id={} updated_at={}",
                other.pid,
                other.baas_user_id,
                state,
                extras
                    .pointer("/friends/appInfo:appId")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                updated_at.timestamp()
            );
            Ok(Some(json!({
                "userId":other.baas_user_id,"state":state,"extras":extras,"pf":1,
                "updatedAt":updated_at.timestamp(),
                "logoutAt":logout_at.map(|value| value.timestamp()).unwrap_or(0)
            })))
        }
        (None, Some((status, app_id, app_field, updated_at))) => {
            eprintln!(
                "console-friend-presence resolved friend_pid={} user={} source=desktop status={} app_id={} updated_at={}",
                other.pid,
                other.baas_user_id,
                status,
                app_id,
                updated_at.timestamp()
            );
            Ok(Some(desktop_presence_value(
                &other.baas_user_id,
                status,
                &app_id,
                &app_field,
                updated_at,
            )))
        }
        (None, None) => {
            eprintln!(
                "console-friend-presence resolved friend_pid={} user={} source=none",
                other.pid, other.baas_user_id
            );
            Ok(None)
        }
    }
}

async fn friend_rows(db: &PgPool, pid: i64) -> sqlx::Result<Vec<(i64, DateTime<Utc>, bool, bool)>> {
    sqlx::query_as("SELECT CASE WHEN f.pid_low = $1 THEN f.pid_high ELSE f.pid_low END, f.created_at, EXISTS(SELECT 1 FROM console_friend_favorites v WHERE v.owner_pid = $1 AND v.friend_pid = CASE WHEN f.pid_low = $1 THEN f.pid_high ELSE f.pid_low END), NOT EXISTS(SELECT FROM penne_muted_presence m WHERE m.recipient_pid=$1 AND m.source_pid=CASE WHEN f.pid_low=$1 THEN f.pid_high ELSE f.pid_low END) FROM friendships f WHERE f.pid_low = $1 OR f.pid_high = $1 ORDER BY f.created_at DESC")
        .bind(pid).fetch_all(db).await
}

fn friend_list_etag(caller_id: &str, rows: &[(i64, DateTime<Utc>, bool, bool)]) -> String {
    let mut digest = Sha256::new();
    digest.update(caller_id.as_bytes());
    let mut sorted: Vec<_> = rows.iter().collect();
    sorted.sort_by_key(|(pid, _, _, _)| pid);
    for (pid, created_at, favorite, online_notification) in sorted {
        digest.update(pid.to_be_bytes());
        digest.update(created_at.timestamp_micros().to_be_bytes());
        digest.update([u8::from(*favorite),u8::from(*online_notification)]);
    }
    format!("\"{}\"", hex::encode(&digest.finalize()[..8]))
}
