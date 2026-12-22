use crate::console::*;

pub(crate) async fn friends(db: &PgPool, caller: &Identity, count: usize) -> HttpResponse {
    let pids = match friend_rows(db, caller.pid).await {
        Ok(value) => value,
        Err(err) => {
            eprintln!("console friend list query failed pid={}: {err}", caller.pid);
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "friends unavailable",
            );
        }
    };
    let row_count = pids.len();
    let etag = friend_list_etag(&caller.baas_user_id, &pids);
    let mut items = Vec::new();
    for (pid, created_at, favorite, online_notification) in pids {
        match identity(db, pid).await {
            Ok(Some(other)) => {
                let presence = match friend_presence(db, &other).await {
                    Ok(value) => value,
                    Err(err) => {
                        eprintln!(
                            "console friend presence failed pid={} friend_pid={pid}: {err}",
                            caller.pid
                        );
                        return json_error(
                            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                            "friends unavailable",
                        );
                    }
                };
                items.push(friend_object(
                    caller,
                    &other,
                    created_at,
                    favorite,
                    online_notification,
                    presence,
                ));
            }
            Ok(None) => {
                eprintln!(
                    "console friend list omitted unavailable profile pid={} friend_pid={pid}",
                    caller.pid
                );
            }
            Err(err) => {
                eprintln!(
                    "console friend list profile failed pid={} friend_pid={pid}: {err}",
                    caller.pid
                );
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "friends unavailable",
                );
            }
        }
    }
    eprintln!(
        "console friend list pid={} baas_user_id={} rows={row_count} items={}",
        caller.pid,
        caller.baas_user_id,
        items.len()
    );
    items.truncate(count);
    HttpResponse::Ok()
        .insert_header(("ETag", etag.clone()))
        .json(json!({"items":items,"count":count,"itemsPerPage":count,"etag":etag}))
}
