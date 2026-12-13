use crate::desktop::*;

pub(crate) async fn presence(
    state: web::Data<State>,
    console: web::Data<crate::console::ConsoleState>,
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
        eprintln!(
            "desktop-presence rejected pid={} status={} app_id_length={} app_detail_length={}",
            account.pid,
            status,
            app_id.len(),
            app_detail.len()
        );
        return error(StatusCode::BAD_REQUEST, "invalid presence");
    }
    eprintln!(
        "desktop-presence received pid={} status={} app_id={} app_field_bytes={} app_detail_bytes={}",
        account.pid,
        status,
        app_id,
        app_field.len(),
        app_detail.len()
    );
    match sqlx::query_scalar::<_, DateTime<Utc>>("INSERT INTO desktop_presence (pid,status,app_id,app_detail,app_field,expires_at) VALUES ($1,$2,$3,$4,$5,now()+interval '90 seconds') ON CONFLICT (pid) DO UPDATE SET status=EXCLUDED.status,app_id=EXCLUDED.app_id,app_detail=EXCLUDED.app_detail,app_field=EXCLUDED.app_field,updated_at=now(),expires_at=EXCLUDED.expires_at RETURNING updated_at")
        .bind(account.pid).bind(status as i32).bind(app_id.to_ascii_lowercase()).bind(app_detail).bind(&app_field).fetch_one(&state.db).await {
        Ok(updated_at) => {
            eprintln!("desktop-presence stored pid={} status={} app_id={} updated_at={} expires_in_seconds=90", account.pid, status, app_id, updated_at.timestamp());
            let user_id = sqlx::query_scalar::<_, String>("SELECT baas_user_id FROM console_profiles WHERE pid = $1")
                .bind(account.pid).fetch_optional(&state.db).await;
            match user_id {
                Ok(Some(user_id)) => {
                let receivers = console.broadcast_presence(user_id.clone(), crate::console::desktop_presence_value(
                    &user_id, status as i32, app_id, &app_field, updated_at,
                ));
                eprintln!("desktop-presence broadcast pid={} baas_user_id={} receivers={}", account.pid, user_id, receivers);
                }
                Ok(None) => eprintln!("desktop-presence broadcast skipped pid={} reason=no_console_profile", account.pid),
                Err(err) => eprintln!("desktop-presence profile lookup failed pid={}: {err}", account.pid),
            }
            HttpResponse::NoContent().finish()
        }
        Err(err) => {
            eprintln!("desktop-presence storage failed pid={}: {err}", account.pid);
            error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable")
        }
    }
}
