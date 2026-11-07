use crate::desktop::*;

pub(crate) async fn guest(state: web::Data<State>, body: web::Json<Value>) -> HttpResponse {
    let username = text(&body, "username").trim();
    if !valid_username(username) {
        return error(StatusCode::BAD_REQUEST, "invalid username");
    }
    let mut random = [0u8; 32];
    let _ = SysRng.try_fill_bytes(&mut random);
    let password_hash =
        match web::block(move || bcrypt::hash(hex::encode(random), bcrypt::DEFAULT_COST)).await {
            Ok(Ok(value)) => value,
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed"),
            Ok(Err(_)) => {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed");
            }
        };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    if sqlx::query("SELECT pg_advisory_xact_lock(1800000000)")
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    if sqlx::query("SELECT setval('account_pid_seq', GREATEST((SELECT last_value FROM account_pid_seq), COALESCE((SELECT max(pid) FROM accounts), 1800000000)), true)").execute(&mut *tx).await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    let pid: i64 = match sqlx::query_scalar("SELECT nextval('account_pid_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    let email = format!("guest-{pid}@mystiko.invalid");
    let account = sqlx::query_as::<_, Account>(
        "INSERT INTO accounts (pid, username, email, password_hash, nex_password, friend_code, is_guest, profile) VALUES ($1,$2,$3,$4,$5,$6,true,$7) RETURNING pid, username, email, password_hash, nex_password, friend_code, email_verified, disabled, account_level, mii_name")
        .bind(pid).bind(username).bind(email).bind(password_hash).bind(new_nex_password())
        .bind(format!("{pid:012}")).bind(json!({"name":username,"image":"","mii":""}))
        .fetch_one(&mut *tx).await;
    let account = match account {
        Ok(value) => value,
        Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            return error(StatusCode::CONFLICT, "username already exists");
        }
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed"),
    };
    if tx.commit().await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    match issue_session(&state.db, &account).await {
        Ok(session) => HttpResponse::Created()
            .json(json!({"nex_token":session.token,"account":session.account})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "session creation failed"),
    }
}
