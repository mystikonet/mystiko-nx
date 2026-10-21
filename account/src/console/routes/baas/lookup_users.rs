use crate::console::*;

pub(crate) async fn lookup_users(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
) -> HttpResponse {
    let Some(_) = baas_identity(db, console, request).await else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "token required");
    };
    let mut items = Vec::new();
    for (key, values) in url::form_urlencoded::parse(request.query_string().as_bytes()) {
        if !key.contains("$in") {
            continue;
        }
        for value in values.split(',').take(100) {
            let result = if key.contains("friendCode") {
                let stored_code = crate::canonical_friend_code(value);
                sqlx::query_scalar::<_, i64>(
                    "SELECT pid FROM accounts WHERE friend_code = $1 AND NOT disabled",
                )
                .bind(stored_code)
                .fetch_optional(db)
                .await
            } else {
                sqlx::query_scalar::<_, i64>(
                    "SELECT pid FROM console_profiles WHERE baas_user_id = $1",
                )
                .bind(value)
                .fetch_optional(db)
                .await
            };
            if let Ok(Some(pid)) = result
                && let Ok(Some(target)) = identity(db, pid).await
            {
                items.push(user_object(&target, ""));
            }
        }
    }
    HttpResponse::Ok().json(json!({"count":items.len(),"itemsPerPage":items.len(),"items":items}))
}
