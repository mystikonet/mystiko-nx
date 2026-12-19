use crate::desktop::*;

pub(crate) async fn guest(state: web::Data<State>, body: web::Json<Value>) -> HttpResponse {
    let username = text(&body, "username").trim();
    if !valid_username(username) {
        return error(StatusCode::BAD_REQUEST, "invalid username");
    }
    let mut random = [0u8; 32];
    let _ = SysRng.try_fill_bytes(&mut random);
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    if sqlx::query("SELECT pg_advisory_xact_lock(2000)")
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    let pid: i64 = match sqlx::query_scalar("SELECT identity.next_pid()")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    let email = format!("guest-{pid}@mystiko.invalid");
    let password = password_digest(pid, &hex::encode(random));
    let password_hash = match web::block(move || bcrypt::hash(password, bcrypt::DEFAULT_COST)).await
    {
        Ok(Ok(value)) => value,
        _ => return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed"),
    };
    let account = sqlx::query("INSERT INTO identity.accounts (pid, username, email, password_hash, nex_password) VALUES ($1,$2,$3,$4,$5)")
        .bind(pid).bind(username).bind(email).bind(password_hash).bind(new_nex_password())
        .execute(&mut *tx).await;
    let account = match account {
        Ok(_) => {
            if sqlx::query("INSERT INTO switch.account_profiles (pid, friend_code, is_guest, profile) VALUES ($1,$2,true,$3)")
                .bind(pid).bind(format!("{pid:012}")).bind(json!({"name":username,"image":"","mii":""}))
                .execute(&mut *tx).await.is_err() {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed");
            }
            match sqlx::query_as::<_, Account>("SELECT pid, username, email, password_hash, nex_password, friend_code, email_verified, disabled, account_level, mii_name FROM accounts WHERE pid = $1")
                .bind(pid).fetch_one(&mut *tx).await {
                Ok(value) => value,
                Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "account creation failed"),
            }
        }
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
