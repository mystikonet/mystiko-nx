use crate::console::*;

pub(crate) async fn send_friend_request(
    db: &PgPool,
    caller: &Identity,
    body: &[u8],
) -> HttpResponse {
    let parsed: Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(_) => return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid request"),
    };
    let receiver = parsed
        .get("receiverId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let code = parsed
        .get("friendCode")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let target_pid: Option<i64> = if !receiver.is_empty() {
        sqlx::query_scalar("SELECT pid FROM console_profiles WHERE baas_user_id = $1")
            .bind(receiver)
            .fetch_optional(db)
            .await
            .ok()
            .flatten()
    } else {
        let stored_code = crate::canonical_friend_code(code);
        sqlx::query_scalar("SELECT pid FROM accounts WHERE friend_code = $1")
            .bind(stored_code)
            .fetch_optional(db)
            .await
            .ok()
            .flatten()
    };
    let Some(target_pid) = target_pid else {
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "user not found");
    };
    if target_pid == caller.pid {
        return json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "cannot add yourself",
        );
    }
    let Some(target) = identity(db, target_pid).await.ok().flatten() else {
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "user not found");
    };
    let already_friends: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low = LEAST($1,$2) AND pid_high = GREATEST($1,$2))")
        .bind(caller.pid).bind(target.pid).fetch_one(db).await.unwrap_or(false);
    if already_friends {
        return json_error(actix_web::http::StatusCode::CONFLICT, "already friends");
    }
    if sqlx::query("INSERT INTO friend_requests (sender_pid,recipient_pid) VALUES ($1,$2) ON CONFLICT DO NOTHING")
        .bind(caller.pid).bind(target.pid).execute(db).await.is_err() {
        return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,"friend request failed");
    }
    HttpResponse::Created().json(friend_request_object(
        caller,
        &target,
        Utc::now(),
        "PENDING",
    ))
}
