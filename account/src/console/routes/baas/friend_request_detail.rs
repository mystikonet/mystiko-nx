use crate::console::*;

pub(crate) async fn friend_request_detail(
    db: &PgPool,
    caller: &Identity,
    id: &str,
    request: &HttpRequest,
    body: &[u8],
) -> HttpResponse {
    let rows: Vec<(i64, DateTime<Utc>)> = match sqlx::query_as(
        "SELECT sender_pid,created_at FROM friend_requests WHERE recipient_pid = $1",
    )
    .bind(caller.pid)
    .fetch_all(db)
    .await
    {
        Ok(value) => value,
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend requests unavailable",
            );
        }
    };
    for (sender_pid, created_at) in rows {
        let Some(sender) = identity(db, sender_pid).await.ok().flatten() else {
            continue;
        };
        if friend_request_id(&sender, caller) != id {
            continue;
        }
        if request.method() != Method::PATCH {
            return HttpResponse::Ok().json(friend_request_object(
                &sender, caller, created_at, "PENDING",
            ));
        }
        let parsed: Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(_) => return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid patch"),
        };
        let state = parsed
            .as_array()
            .and_then(|operations| {
                operations
                    .iter()
                    .find(|op| op.get("path").and_then(Value::as_str) == Some("/state"))
            })
            .and_then(|op| op.get("value"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if state != "AUTHORIZED" && state != "REJECTED" {
            return HttpResponse::Ok().json(friend_request_object(
                &sender, caller, created_at, "PENDING",
            ));
        }
        let mut tx = match db.begin().await {
            Ok(value) => value,
            Err(_) => {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "database unavailable",
                );
            }
        };
        if sqlx::query("DELETE FROM friend_requests WHERE sender_pid = $1 AND recipient_pid = $2")
            .bind(sender.pid)
            .bind(caller.pid)
            .execute(&mut *tx)
            .await
            .is_err()
        {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend request update failed",
            );
        }
        if state == "AUTHORIZED" && sqlx::query("WITH added AS (INSERT INTO friendships(pid_low,pid_high) VALUES(LEAST($1,$2),GREATEST($1,$2)) ON CONFLICT DO NOTHING RETURNING 1)
        INSERT INTO penne_outbox(recipient_pid,source_pid,kind) SELECT $1,$2,'friend_request_authorized' FROM added")
            .bind(sender.pid).bind(caller.pid).execute(&mut *tx).await.is_err() {
            return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,"friend request update failed");
        }
        if tx.commit().await.is_err() {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend request update failed",
            );
        }
        if state == "AUTHORIZED" {
            eprintln!(
                "console friendship accepted pid_low={} pid_high={}",
                sender.pid.min(caller.pid),
                sender.pid.max(caller.pid)
            );
        }
        return HttpResponse::Ok().json(friend_request_object(&sender, caller, created_at, state));
    }
    json_error(
        actix_web::http::StatusCode::NOT_FOUND,
        "friend request not found",
    )
}
