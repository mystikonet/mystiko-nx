use crate::console::*;

pub(crate) async fn friend_detail(
    db: &PgPool,
    caller: &Identity,
    friend_id: &str,
    method: &Method,
    body: &[u8],
) -> HttpResponse {
    let Some(other) = identity_by_baas(db, friend_id).await.ok().flatten() else {
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "friend not found");
    };
    let row: sqlx::Result<Option<(DateTime<Utc>, bool, bool)>> = sqlx::query_as("SELECT f.created_at, EXISTS(SELECT 1 FROM console_friend_favorites v WHERE v.owner_pid = $1 AND v.friend_pid = $2), NOT EXISTS(SELECT FROM penne_muted_presence WHERE recipient_pid=$1 AND source_pid=$2) FROM friendships f WHERE f.pid_low = LEAST($1,$2) AND f.pid_high = GREATEST($1,$2)")
        .bind(caller.pid).bind(other.pid).fetch_optional(db).await;
    let (created_at, mut favorite, mut online_notification) = match row {
        Ok(Some(row)) => row,
        Ok(None) => return json_error(actix_web::http::StatusCode::NOT_FOUND, "friend not found"),
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend unavailable",
            );
        }
    };
    if *method == Method::DELETE {
        let mut tx = match db.begin().await {
            Ok(value) => value,
            Err(_) => {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "friend removal failed",
                );
            }
        };
        if sqlx::query("DELETE FROM console_friend_favorites WHERE (owner_pid = $1 AND friend_pid = $2) OR (owner_pid = $2 AND friend_pid = $1)")
            .bind(caller.pid).bind(other.pid).execute(&mut *tx).await.is_err()
            || sqlx::query("DELETE FROM friendships WHERE pid_low = LEAST($1,$2) AND pid_high = GREATEST($1,$2)")
                .bind(caller.pid).bind(other.pid).execute(&mut *tx).await.is_err()
            || tx.commit().await.is_err()
        {
            return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "friend removal failed");
        }
        return HttpResponse::NoContent().finish();
    }
    if *method == Method::PATCH {
        let Ok(operations) = serde_json::from_slice::<Vec<Value>>(body) else {
            return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid patch");
        };
        for operation in operations {
            let path = operation
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !matches!(path, "/isFavorite" | "/onlineNotification") {
                return json_error(
                    actix_web::http::StatusCode::BAD_REQUEST,
                    "unsupported friend field",
                );
            }
            let Some(next) = operation.get("value").and_then(Value::as_bool) else {
                return json_error(
                    actix_web::http::StatusCode::BAD_REQUEST,
                    "invalid friend preference",
                );
            };
            if path == "/onlineNotification" {
                let query = if next {
                    "DELETE FROM penne_muted_presence WHERE recipient_pid=$1 AND source_pid=$2"
                } else {
                    "INSERT INTO penne_muted_presence(recipient_pid,source_pid) VALUES($1,$2) ON CONFLICT DO NOTHING"
                };
                if sqlx::query(query)
                    .bind(caller.pid)
                    .bind(other.pid)
                    .execute(db)
                    .await
                    .is_err()
                {
                    return HttpResponse::ServiceUnavailable().finish();
                }
                online_notification = next;
                continue;
            }
            let result = if next {
                sqlx::query("INSERT INTO console_friend_favorites (owner_pid, friend_pid) VALUES ($1,$2) ON CONFLICT DO NOTHING")
                    .bind(caller.pid).bind(other.pid).execute(db).await
            } else {
                sqlx::query(
                    "DELETE FROM console_friend_favorites WHERE owner_pid = $1 AND friend_pid = $2",
                )
                .bind(caller.pid)
                .bind(other.pid)
                .execute(db)
                .await
            };
            if result.is_err() {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "favorite update failed",
                );
            }
            favorite = next;
        }
    }
    let presence = match friend_presence(db, &other).await {
        Ok(value) => value,
        Err(err) => {
            eprintln!(
                "console friend presence failed pid={} friend_pid={}: {err}",
                caller.pid, other.pid
            );
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend unavailable",
            );
        }
    };
    HttpResponse::Ok().json(friend_object(
        caller,
        &other,
        created_at,
        favorite,
        online_notification,
        presence,
    ))
}
