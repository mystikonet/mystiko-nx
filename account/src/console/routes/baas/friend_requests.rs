use crate::console::*;

/*
    i could honestly merge all the friend request routes into this file and i don't think anyone would care, but too late now
*/

pub(crate) async fn friend_requests(db: &PgPool, caller: &Identity, inbox: bool) -> HttpResponse {
    let rows: sqlx::Result<Vec<(i64, DateTime<Utc>)>> = if inbox {
        sqlx::query_as("SELECT sender_pid,created_at FROM friend_requests WHERE recipient_pid = $1 ORDER BY created_at DESC")
            .bind(caller.pid).fetch_all(db).await
    } else {
        sqlx::query_as("SELECT recipient_pid,created_at FROM friend_requests WHERE sender_pid = $1 ORDER BY created_at DESC")
            .bind(caller.pid).fetch_all(db).await
    };
    let rows = match rows {
        Ok(value) => value,
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friend requests unavailable",
            );
        }
    };
    let mut items = Vec::new();
    for (pid, created_at) in rows {
        if let Ok(Some(other)) = identity(db, pid).await {
            let (sender, recipient) = if inbox {
                (&other, caller)
            } else {
                (caller, &other)
            };
            items.push(friend_request_object(
                sender, recipient, created_at, "PENDING",
            ));
        }
    }
    HttpResponse::Ok().json(json!({"items":items,"count":if inbox {100} else {300},"itemsPerPage":items.len(),"etag":""}))
}
