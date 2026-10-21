use crate::desktop::*;

pub(crate) async fn presence(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let status = body.get("status").and_then(Value::as_i64).unwrap_or(-1);
    let app_id = text(&body, "app_id");
    let app_detail = text(&body, "app_detail");
    let Some(app_field) = decoded(text(&body, "app_field"), 4096) else {
        return error(StatusCode::BAD_REQUEST, "invalid presence");
    };
    if !(0..=2).contains(&status)
        || (!app_id.is_empty() && !valid_title_id(app_id))
        || app_detail.len() > 256
    {
        return error(StatusCode::BAD_REQUEST, "invalid presence");
    }
    match sqlx::query("INSERT INTO desktop_presence (pid,status,app_id,app_detail,app_field,expires_at) VALUES ($1,$2,$3,$4,$5,now()+interval '90 seconds') ON CONFLICT (pid) DO UPDATE SET status=EXCLUDED.status,app_id=EXCLUDED.app_id,app_detail=EXCLUDED.app_detail,app_field=EXCLUDED.app_field,updated_at=now(),expires_at=EXCLUDED.expires_at")
        .bind(account.pid).bind(status as i32).bind(app_id.to_ascii_lowercase()).bind(app_detail).bind(app_field).execute(&state.db).await {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
