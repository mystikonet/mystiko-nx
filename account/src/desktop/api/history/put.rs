use crate::desktop::*;

pub(crate) async fn merge_history(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Some(items) = body
        .get("history")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 500)
    else {
        return error(StatusCode::BAD_REQUEST, "invalid history");
    };
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    for item in items {
        let Some(title) = title_id(text(item, "title_id")) else {
            return error(StatusCode::BAD_REQUEST, "invalid title id");
        };
        let name = text(item, "name");
        let icon = text(item, "icon");
        let seconds = item.get("seconds").and_then(Value::as_i64).unwrap_or(0);
        let played = if text(item, "last_played").is_empty() {
            Some(Utc::now())
        } else {
            DateTime::parse_from_rfc3339(text(item, "last_played"))
                .ok()
                .map(|value| value.with_timezone(&Utc))
        };
        if name.len() > 160
            || decoded(icon, 1024 * 1024).is_none()
            || seconds < 0
            || played.is_none()
        {
            return error(StatusCode::BAD_REQUEST, "invalid history item");
        }
        if sqlx::query("INSERT INTO desktop_history (pid,title_id,name,icon,seconds,last_played) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (pid,title_id) DO UPDATE SET name=EXCLUDED.name,icon=CASE WHEN EXCLUDED.icon='' THEN desktop_history.icon ELSE EXCLUDED.icon END,seconds=GREATEST(desktop_history.seconds,EXCLUDED.seconds),last_played=GREATEST(desktop_history.last_played,EXCLUDED.last_played)")
            .bind(account.pid).bind(title).bind(name).bind(icon).bind(seconds).bind(played.unwrap()).execute(&mut *tx).await.is_err() {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
        }
    }
    if tx.commit().await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    history(state, request).await
}
