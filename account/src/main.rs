/*
    MystikoNX Account: BaaS, Nintendo Accounts, Penne notification system, etc. reimplementations for the Nintendo Switch
    Copyright (C) 2026 Mystiko Network

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU Affero General Public License as published
    by the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU Affero General Public License for more details.

    You should have received a copy of the GNU Affero General Public License
    along with this program.  If not, see <https://www.gnu.org/licenses/>.
*/

// apologies to anyone who has to fix this code. again.

use actix_web::middleware::DefaultHeaders;
use actix_web::{
    App, HttpRequest, HttpResponse, HttpServer, Responder, delete, get, post, put, web,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bcrypt::{DEFAULT_COST, hash, verify};
use chrono::{Duration, Utc};
use rand::{TryRng, rngs::SysRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool, postgres::PgPoolOptions};
use std::env;
use subtle::ConstantTimeEq;
use uuid::Uuid;

mod console;
mod desktop;

#[derive(Clone)]
struct State {
    db: PgPool,
    internal_token: String,
}

#[derive(FromRow)]
struct Account {
    pid: i64,
    username: String,
    email: String,
    password_hash: String,
    nex_password: String,
    friend_code: String,
    email_verified: bool,
    disabled: bool,
    account_level: i32,
    mii_name: String,
}

#[derive(Serialize)]
struct PublicAccount {
    pid: i64,
    username: String,
    email: String,
    friend_code: String,
    email_verified: bool,
    account_level: i32,
    mii_name: String,
}

impl From<&Account> for PublicAccount {
    fn from(value: &Account) -> Self {
        Self {
            pid: value.pid,
            username: value.username.clone(),
            email: value.email.clone(),
            friend_code: value.friend_code.clone(),
            email_verified: value.email_verified,
            account_level: value.account_level,
            mii_name: value.mii_name.clone(),
        }
    }
}

#[derive(Deserialize)]
struct RegisterRequest {
    username: String,
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct ValidateRequest {
    token: String,
}

#[derive(Deserialize)]
struct FriendRequestBody {
    friend_code: String,
}

#[derive(Serialize, FromRow)]
struct FriendSummary {
    pid: i64,
    username: String,
    friend_code: String,
    mii_name: String,
}

#[derive(Serialize)]
struct SessionResponse {
    token: String,
    account: PublicAccount,
}

#[derive(Serialize)]
struct NexAccountResponse {
    pid: i32,
    account_level: i32,
    mii_name: String,
    username: String,
    nex_password: String,
}

#[derive(Serialize)]
struct NexLoginResponse {
    pid: i32,
    username: String,
    nex_password: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

fn error(status: actix_web::http::StatusCode, message: &'static str) -> HttpResponse {
    HttpResponse::build(status).json(ErrorResponse { error: message })
}

fn internal_allowed(request: &HttpRequest, state: &State) -> bool {
    let supplied = request
        .headers()
        .get("X-Mystiko-Internal-Token")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    !state.internal_token.is_empty()
        && supplied.len() == state.internal_token.len()
        && bool::from(supplied.as_bytes().ct_eq(state.internal_token.as_bytes()))
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

async fn requester(db: &PgPool, request: &HttpRequest) -> Result<Option<Account>, sqlx::Error> {
    let Some(token) = request
        .headers()
        .get("Authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        return Ok(None);
    };
    account_by_token(db, token).await
}

pub(crate) async fn account_by_token(db: &PgPool, token: &str) -> sqlx::Result<Option<Account>> {
    let t_hash = token_hash(token);
    // println!("checking session revoke");

    let session_res =
        sqlx::query_as::<_, (i64, chrono::DateTime<Utc>, Option<chrono::DateTime<Utc>>)>(
            "SELECT pid, expires_at, revoked_at FROM sessions WHERE token_hash = $1",
        )
        .bind(t_hash)
        .fetch_optional(db)
        .await?;

    let pid = match session_res {
        Some((pid, expires_at, revoked_at)) => {
            if revoked_at.is_some() || expires_at <= Utc::now() {
                // println!("session revoked or expired");
                return Ok(None);
            }
            // println!("session found and active");
            pid
        }
        None => {
            println!("no session found matching token hash");
            return Ok(None);
        }
    };

    let account_basic =
        sqlx::query_scalar::<_, bool>("SELECT disabled FROM accounts WHERE pid = $1")
            .bind(pid)
            .fetch_optional(db)
            .await?;

    match account_basic {
        Some(disabled) => {
            if disabled {
                return Ok(None);
            }
        }
        None => {
            println!("session points to a non-existent account PID");
            return Ok(None);
        }
    }

    let is_banned =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM account_bans WHERE pid = $1)")
            .bind(pid)
            .fetch_one(db)
            .await?;

    if is_banned {
        return Ok(None);
    }

    // println!("fetching full account record");
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE a.pid = $1",
    )
    .bind(pid)
    .fetch_optional(db)
    .await?;

    if account.is_some() {
        // println!("full account record retrieved successfully");
    } else {
        // println!("account vanished between checks");
    }

    Ok(account)
}

async fn issue_session(db: &PgPool, account: &Account) -> sqlx::Result<SessionResponse> {
    let token = format!("mys1.{}.{}", Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO sessions (id, pid, token_hash, expires_at) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(account.pid)
        .bind(token_hash(&token))
        .bind(Utc::now() + Duration::days(30))
        .execute(db)
        .await?;
    // eprintln!("Account session registered for pid={}", account.pid);
    Ok(SessionResponse {
        token,
        account: PublicAccount::from(account),
    })
}

fn valid_username(value: &str) -> bool {
    let len = value.chars().count();
    (3..=16).contains(&len)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn new_nex_password() -> String {
    let mut bytes = [0u8; 12];
    let _ = SysRng.try_fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn password_digest(pid: i64, password: &str) -> String {
    let mut digest = Sha256::new();
    digest.update((pid as i32).to_le_bytes());
    digest.update([0x02, 0x65, 0x43, 0x46]);
    digest.update(password.as_bytes());
    hex::encode(digest.finalize())
}

fn canonical_friend_code(value: &str) -> String {
    let value = value.trim();
    let digits = value
        .strip_prefix("MY-")
        .or_else(|| value.strip_prefix("SW-"))
        .unwrap_or(value)
        .replace('-', "");
    if digits.len() == 12 && digits.bytes().all(|digit| digit.is_ascii_digit()) {
        digits
    } else {
        value.to_owned()
    }
}

pub(crate) async fn ensure_switch_profile(
    db: &PgPool,
    pid: i64,
) -> sqlx::Result<Option<(String, String)>> {
    let (username, wiiu_mii_name, wiiu_mii): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT a.username, w.mii_name, w.mii_data FROM identity.accounts a LEFT JOIN wiiu.user_profiles w ON w.pid = a.pid WHERE a.pid = $1")
            .bind(pid)
            .fetch_one(db)
            .await?;
    let mii_name = wiiu_mii_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| username.clone());
    let mii = wiiu_mii
        .map(|data| data.chars().filter(|character| !character.is_ascii_whitespace()).collect::<String>())
        .filter(|data| {
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .is_ok_and(|bytes| bytes.len() == 96)
        })
        .unwrap_or_default();
    let profile = serde_json::json!({"name":username,"image":"","mii":mii});
    let result = sqlx::query("INSERT INTO switch.account_profiles(pid, friend_code, mii_name, profile) VALUES ($1, lpad($1::text, 12, '0'), $2, $3) ON CONFLICT (pid) DO NOTHING")
        .bind(pid)
        .bind(&mii_name)
        .bind(profile)
        .execute(db)
        .await?;
    Ok((result.rows_affected() == 1).then_some((mii_name, mii)))
}

#[post("/v1/accounts")]
async fn register(state: web::Data<State>, body: web::Json<RegisterRequest>) -> impl Responder {
    let username = body.username.trim();
    let email = body.email.trim().to_ascii_lowercase();
    if !valid_username(username)
        || email.len() > 254
        || !email.contains('@')
        || body.password.len() < 12
    {
        return error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid account fields",
        );
    }
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    if let Err(err) = sqlx::query("SELECT pg_advisory_xact_lock(2000)")
        .execute(&mut *transaction)
        .await
    {
        eprintln!("account registration PID lock failed: {err}");
        return error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        );
    }
    let pid: i64 = match sqlx::query_scalar("SELECT identity.next_pid()")
        .fetch_one(&mut *transaction)
        .await
    {
        Ok(value) => value,
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    let friend_code = format!("{pid:012}");
    let nex_password = new_nex_password();
    let password = password_digest(pid, &body.password);
    let Ok(Ok(password_hash)) = web::block(move || hash(password, DEFAULT_COST)).await else {
        return error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "password hashing failed",
        );
    };
    let result = sqlx::query(
        "INSERT INTO identity.accounts (pid, username, email, password_hash, nex_password) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(pid)
    .bind(username)
    .bind(email)
    .bind(password_hash)
    .bind(nex_password)
    .execute(&mut *transaction)
    .await;
    let account = match result {
        Ok(_) => {
            if sqlx::query("INSERT INTO switch.account_profiles (pid, friend_code) VALUES ($1, $2)")
                .bind(pid)
                .bind(friend_code)
                .execute(&mut *transaction)
                .await
                .is_err()
            {
                return error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "profile creation failed",
                );
            }
            match sqlx::query_as::<_, Account>("SELECT pid, username, email, password_hash, nex_password, friend_code, email_verified, disabled, account_level, mii_name FROM accounts WHERE pid = $1")
                .bind(pid).fetch_one(&mut *transaction).await {
                Ok(value) => value,
                Err(_) => return error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "account lookup failed"),
            }
        }
        Err(sqlx::Error::Database(ref db_error)) if db_error.is_unique_violation() => {
            let constraint = db_error.constraint().unwrap_or_default();
            match constraint {
                "accounts_email_key" | "accounts_email_lower_idx" => {
                    return error(
                        actix_web::http::StatusCode::CONFLICT,
                        "email already exists",
                    );
                }
                "accounts_username_key" | "accounts_username_lower_idx" => {
                    return error(
                        actix_web::http::StatusCode::CONFLICT,
                        "username already exists",
                    );
                }
                _ => {
                    eprintln!("account registration unique constraint: {constraint}");
                    return error(
                        actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                        "account creation failed",
                    );
                }
            }
        }
        Err(err) => {
            eprintln!("account registration insert failed: {err}");
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    if transaction.commit().await.is_err() {
        return error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        );
    }
    match issue_session(&state.db, &account).await {
        Ok(session) => HttpResponse::Created().json(session),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "session creation failed",
        ),
    }
}

#[post("/v1/sessions")]
async fn login(state: web::Data<State>, body: web::Json<LoginRequest>) -> impl Responder {
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE (lower(a.email) = lower($1) OR lower(a.username) = lower($1)) AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)",
    )
    .bind(body.email.trim())
    .fetch_optional(&state.db)
    .await;
    let mut account = match account {
        Ok(Some(account)) => account,
        Ok(None) => {
            eprintln!("account sign-in failed: account missing or banned");
            return error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid credentials",
            );
        }
        Err(err) => {
            eprintln!("account sign-in lookup failed: {err}");
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    let password = body.password.clone();
    let password_hash = account.password_hash.clone();
    let password = password_digest(account.pid, &password);
    match web::block(move || verify(password, &password_hash)).await {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => {
            eprintln!("account sign-in failed: password mismatch");
            return error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid credentials",
            );
        }
        Ok(Err(err)) => {
            eprintln!("account sign-in password hash invalid: {err}");
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "password verification failed",
            );
        }
        Err(err) => {
            eprintln!("account sign-in verifier unavailable: {err}");
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "password verification failed",
            );
        }
    }
    if account.disabled {
        return error(actix_web::http::StatusCode::FORBIDDEN, "account disabled");
    }
    match ensure_switch_profile(&state.db, account.pid).await {
        Ok(Some((mii_name, _))) => account.mii_name = mii_name,
        Ok(None) => {}
        Err(err) => {
            eprintln!("account sign-in profile creation failed: {err}");
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "profile creation failed",
            );
        }
    }
    match issue_session(&state.db, &account).await {
        Ok(session) => HttpResponse::Ok().json(session),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "session creation failed",
        ),
    }
}

#[get("/v1/sessions/current")]
async fn current(state: web::Data<State>, request: HttpRequest) -> impl Responder {
    let Some(token) = request
        .headers()
        .get("Authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "session required",
        );
    };
    match account_by_token(&state.db, token).await {
        Ok(Some(account)) => {
            let profile = sqlx::query_scalar::<_, serde_json::Value>(
                "SELECT profile FROM accounts WHERE pid=$1",
            )
            .bind(account.pid)
            .fetch_one(&state.db)
            .await;
            match profile {
                Ok(profile) => {
                    let mut value = serde_json::to_value(PublicAccount::from(&account)).unwrap();
                    value["profile"] = desktop::profile_value(profile, &account.username);
                    HttpResponse::Ok().json(value)
                }
                Err(_) => error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "database unavailable",
                ),
            }
        }
        Ok(None) => error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid session"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[delete("/v1/sessions/current")]
async fn logout(state: web::Data<State>, request: HttpRequest) -> impl Responder {
    let Some(token) = request
        .headers()
        .get("Authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "session required",
        );
    };
    match sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash(token))
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => HttpResponse::NoContent().finish(),
        Ok(_) => error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid session"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[post("/v1/friend-requests")]
async fn send_friend_request(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<FriendRequestBody>,
) -> impl Responder {
    let account = match requester(&state.db, &request).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            return error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "session required",
            );
        }
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    let target: Option<(i64,)> = match sqlx::query_as("SELECT pid FROM accounts WHERE friend_code = $1 AND NOT disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = accounts.pid)")
        .bind(canonical_friend_code(&body.friend_code)).fetch_optional(&state.db).await
    {
        Ok(value) => value,
        Err(_) => return error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    let Some((target_pid,)) = target else {
        return error(
            actix_web::http::StatusCode::NOT_FOUND,
            "friend code not found",
        );
    };
    if target_pid == account.pid {
        return error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "cannot add yourself",
        );
    }
    let existing: bool = match sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low = LEAST($1,$2) AND pid_high = GREATEST($1,$2))")
        .bind(account.pid).bind(target_pid).fetch_one(&state.db).await
    {
        Ok(value) => value,
        Err(_) => return error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    if existing {
        return error(actix_web::http::StatusCode::CONFLICT, "already friends");
    }
    match sqlx::query("INSERT INTO friend_requests (sender_pid, recipient_pid) VALUES ($1,$2) ON CONFLICT DO NOTHING")
        .bind(account.pid).bind(target_pid).execute(&state.db).await
    {
        Ok(_) => HttpResponse::Accepted().finish(),
        Err(_) => error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}

#[get("/v1/friend-requests")]
async fn list_friend_requests(state: web::Data<State>, request: HttpRequest) -> impl Responder {
    let account = match requester(&state.db, &request).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            return error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "session required",
            );
        }
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    match sqlx::query_as::<_, FriendSummary>("SELECT a.pid, a.username, a.friend_code, a.mii_name FROM friend_requests r JOIN accounts a ON a.pid = r.sender_pid WHERE r.recipient_pid = $1 ORDER BY r.created_at DESC")
        .bind(account.pid).fetch_all(&state.db).await
    {
        Ok(requests) => HttpResponse::Ok().json(requests),
        Err(_) => error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}

#[post("/v1/friend-requests/{sender_pid}/accept")]
async fn accept_friend_request(
    state: web::Data<State>,
    request: HttpRequest,
    sender_pid: web::Path<i64>,
) -> impl Responder {
    let account = match requester(&state.db, &request).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            return error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "session required",
            );
        }
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(_) => {
            return error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    let deleted =
        sqlx::query("DELETE FROM friend_requests WHERE sender_pid = $1 AND recipient_pid = $2")
            .bind(*sender_pid)
            .bind(account.pid)
            .execute(&mut *tx)
            .await;
    let Ok(deleted) = deleted else {
        return error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        );
    };
    if deleted.rows_affected() == 0 {
        return error(
            actix_web::http::StatusCode::NOT_FOUND,
            "friend request not found",
        );
    }
    if sqlx::query("WITH added AS (INSERT INTO friendships(pid_low,pid_high) VALUES(LEAST($1,$2),GREATEST($1,$2)) ON CONFLICT DO NOTHING RETURNING 1)
        INSERT INTO penne_outbox(recipient_pid,source_pid,kind) SELECT $1,$2,'friend_request_authorized' FROM added")
        .bind(*sender_pid).bind(account.pid).execute(&mut *tx).await.is_err()
    {
        return error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    if tx.commit().await.is_err() {
        return error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        );
    }
    eprintln!(
        "friendship accepted pid_low={} pid_high={}",
        account.pid.min(*sender_pid),
        account.pid.max(*sender_pid)
    );
    HttpResponse::NoContent().finish()
}

#[post("/v1/internal/identity/validate")]
async fn validate_identity(
    state: web::Data<State>,
    console: web::Data<console::ConsoleState>,
    request: HttpRequest,
    body: web::Json<ValidateRequest>,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    match console::account_from_nex_token(&state.db, &console, &body.token).await {
        Ok(Some(account)) => HttpResponse::Ok().json(PublicAccount::from(&account)),
        Ok(None) => error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid session"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[post("/v1/internal/nex/validate")]
async fn validate_nex(
    state: web::Data<State>,
    console: web::Data<console::ConsoleState>,
    request: HttpRequest,
    body: web::Json<ValidateRequest>,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    match console::account_from_nex_token(&state.db, &console, &body.token).await {
        Ok(Some(account)) => HttpResponse::Ok().json(NexAccountResponse {
            pid: account.pid as i32,
            account_level: account.account_level,
            mii_name: account.mii_name,
            username: account.username,
            nex_password: account.nex_password,
        }),
        Ok(None) => error(actix_web::http::StatusCode::FORBIDDEN, "invalid session"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[get("/v1/internal/nex/login/{pid}")]
async fn nex_login_data(
    state: web::Data<State>,
    request: HttpRequest,
    pid: web::Path<i64>,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE a.pid = $1 AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)",
    )
    .bind(*pid)
    .fetch_optional(&state.db)
    .await;
    match account {
        Ok(Some(account)) => HttpResponse::Ok().json(NexLoginResponse {
            pid: account.pid as i32,
            username: account.username,
            nex_password: account.nex_password,
        }),
        Ok(None) => error(actix_web::http::StatusCode::NOT_FOUND, "account not found"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[get("/health")]
async fn health(state: web::Data<State>) -> impl Responder {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
    {
        Ok(_) => HttpResponse::Ok().finish(),
        Err(_) => HttpResponse::ServiceUnavailable().finish(),
    }
}

fn valid_title_id(title_id: &str) -> bool {
    title_id.len() == 16 && title_id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[get("/v1/bcat/{title_id}")]
async fn get_bcat(state: web::Data<State>, title_id: web::Path<String>) -> HttpResponse {
    bcat_bundle(state, title_id).await
}

#[get("/api/bcat/{title_id}")]
async fn get_bcat_for_ryujinx(
    state: web::Data<State>,
    title_id: web::Path<String>,
) -> HttpResponse {
    bcat_bundle(state, title_id).await
}

async fn bcat_bundle(state: web::Data<State>, title_id: web::Path<String>) -> HttpResponse {
    if !valid_title_id(&title_id) {
        return error(actix_web::http::StatusCode::BAD_REQUEST, "invalid title id");
    }
    let title_id = title_id.to_ascii_lowercase();
    match sqlx::query_as::<_, (Vec<u8>, String)>(
        "SELECT bundle, sha256 FROM bcat_bundles WHERE title_id = $1",
    )
    .bind(title_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some((bundle, digest))) => HttpResponse::Ok()
            .content_type("application/zip")
            .insert_header(("X-Mystiko-SHA256", digest))
            .body(bundle),
        Ok(None) => HttpResponse::NoContent().finish(),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[put("/v1/internal/bcat/{title_id}")]
async fn put_bcat(
    state: web::Data<State>,
    request: HttpRequest,
    title_id: web::Path<String>,
    body: web::Bytes,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    if !valid_title_id(&title_id) || !body.starts_with(b"PK\x03\x04") {
        return error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid title id or zip bundle",
        );
    }
    let digest = hex::encode(Sha256::digest(&body));
    let title_id = title_id.to_ascii_lowercase();
    match sqlx::query(
        "INSERT INTO bcat_bundles (title_id, bundle, sha256) VALUES ($1, $2, $3) ON CONFLICT (title_id) DO UPDATE SET bundle = EXCLUDED.bundle, sha256 = EXCLUDED.sha256, updated_at = now()",
    )
    .bind(title_id)
    .bind(body.as_ref())
    .bind(digest)
    .execute(&state.db)
    .await
    {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[delete("/v1/internal/bcat/{title_id}")]
async fn delete_bcat(
    state: web::Data<State>,
    request: HttpRequest,
    title_id: web::Path<String>,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    if !valid_title_id(&title_id) {
        return error(actix_web::http::StatusCode::BAD_REQUEST, "invalid title id");
    }
    match sqlx::query("DELETE FROM bcat_bundles WHERE title_id = $1")
        .bind(title_id.to_ascii_lowercase())
        .execute(&state.db)
        .await
    {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[get("/v1/internal/identity/{pid}")]
async fn identity_by_pid(
    state: web::Data<State>,
    request: HttpRequest,
    pid: web::Path<i64>,
) -> impl Responder {
    if !internal_allowed(&request, &state) {
        return error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "internal credential required",
        );
    }
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE a.pid = $1 AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)",
    )
    .bind(*pid)
    .fetch_optional(&state.db)
    .await;
    match account {
        Ok(Some(account)) => HttpResponse::Ok().json(PublicAccount::from(&account)),
        Ok(None) => error(actix_web::http::StatusCode::NOT_FOUND, "account not found"),
        Err(_) => error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        ),
    }
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL is required");
    let internal_token =
        env::var("MYSTIKO_INTERNAL_TOKEN").expect("MYSTIKO_INTERNAL_TOKEN is required");
    assert!(
        internal_token.len() >= 32,
        "MYSTIKO_INTERNAL_TOKEN must be at least 32 bytes"
    );
    let listen = env::var("MYSTIKO_ACCOUNT_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());
    // this is a stupid way of doing it but it works, okay?
    let migration_db = PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url)
        .await
        .map_err(std::io::Error::other)?;
    sqlx::migrate!("./migrations")
        .run(&migration_db)
        .await
        .map_err(std::io::Error::other)?;
    migration_db.close().await;
    let db = PgPoolOptions::new()
        .max_connections(10)
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET search_path TO switch, identity, public")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect(&database_url)
        .await
        .map_err(std::io::Error::other)?;
    let state = web::Data::new(State { db, internal_token });
    let console = web::Data::new(console::ConsoleState::new()?);
    console.start_presence_tasks(state.db.clone());
    HttpServer::new(move || {
        App::new()
            .wrap(DefaultHeaders::new().add(("Cache-Control", "no-store")))
            .app_data(state.clone())
            .app_data(console.clone())
            .app_data(web::JsonConfig::default().limit(32 * 1024 * 1024))
            .service(register)
            .service(login)
            .service(current)
            .service(logout)
            .configure(desktop::configure)
            .service(send_friend_request)
            .service(list_friend_requests)
            .service(accept_friend_request)
            .service(console::routes::penne::delivery::handle)
            .service(console::issue_ryujinx_id_token)
            .service(validate_identity)
            .service(validate_nex)
            .service(nex_login_data)
            .service(identity_by_pid)
            .service(health)
            .service(get_bcat)
            .service(get_bcat_for_ryujinx)
            .service(put_bcat)
            .service(delete_bcat)
            .app_data(web::PayloadConfig::new(32 * 1024 * 1024))
            .route("/", web::post().to(console::fro_stream))
            .default_service(web::to(console::route))
    })
    .h1_allow_half_closed(false)
    .bind(listen)?
    .run()
    .await
}
