use crate::desktop::*;

pub(crate) async fn avatar(
    state: web::Data<State>,
    query: web::Query<std::collections::HashMap<String, String>>,
    request: HttpRequest,
) -> HttpResponse {
    let pid = if let Some(value) = query.get("pid") {
        match value.parse::<i64>() {
            Ok(pid) if pid > 0 => pid,
            _ => return error(StatusCode::BAD_REQUEST, "invalid pid"),
        }
    } else {
        match authenticated(&state, &request).await {
            Ok(account) => account.pid,
            Err(response) => return response,
        }
    };
    let profile = sqlx::query(
        "SELECT a.profile,c.avatar FROM accounts a LEFT JOIN console_profiles c ON c.pid=a.pid WHERE a.pid=$1 AND NOT a.disabled",
    )
    .bind(pid)
    .fetch_optional(&state.db)
    .await;
    match profile {
        Ok(Some(row)) => {
            let value: Value = row.get("profile");
            let image = value
                .get("image")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match decoded(image, 256 * 1024) {
                Some(bytes) if bytes.starts_with(&[0xff, 0xd8]) => {
                    HttpResponse::Ok().content_type("image/jpeg").body(bytes)
                }
                _ => match row.get::<Option<Vec<u8>>, _>("avatar") {
                    Some(bytes) if bytes.starts_with(&[0xff, 0xd8]) => {
                        HttpResponse::Ok().content_type("image/jpeg").body(bytes)
                    }
                    _ => error(StatusCode::NOT_FOUND, "avatar not found"),
                },
            }
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "account not found"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
