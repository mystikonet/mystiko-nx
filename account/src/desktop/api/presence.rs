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
    let app_id = app_id.to_ascii_lowercase();
    let profile_exists: bool = match sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM console_profiles WHERE pid = $1)")
        .bind(account.pid)
        .fetch_one(&state.db)
        .await
    {
        Ok(value) => value,
        Err(err) => {
            eprintln!("desktop-presence profile check failed pid={}: {err}", account.pid);
            return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
        }
    };
    let previous: sqlx::Result<Option<(i32, String, String, Vec<u8>, DateTime<Utc>)>> = sqlx::query_as(
        "SELECT status, app_id, app_detail, app_field, expires_at FROM desktop_presence WHERE pid = $1",
    )
    .bind(account.pid)
    .fetch_optional(&state.db)
    .await;
    match previous {
        Ok(Some((previous_status, previous_app_id, previous_detail, previous_field, expires_at)))
            if profile_exists
                && expires_at > Utc::now()
                && previous_status == status as i32
                && previous_app_id == app_id
                && previous_detail == app_detail
                && previous_field == app_field =>
        {
            match sqlx::query("UPDATE desktop_presence SET expires_at = now() + interval '90 seconds' WHERE pid = $1")
                .bind(account.pid)
                .execute(&state.db)
                .await
            {
                Ok(_) => return HttpResponse::NoContent().finish(),
                Err(err) => {
                    eprintln!("desktop-presence heartbeat failed pid={}: {err}", account.pid);
                    return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
                }
            }
        }
        Ok(_) => {}
        Err(err) => {
            eprintln!("desktop-presence lookup failed pid={}: {err}", account.pid);
            return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
        }
    }
    match sqlx::query_scalar::<_, DateTime<Utc>>("INSERT INTO desktop_presence (pid,status,app_id,app_detail,app_field,expires_at) VALUES ($1,$2,$3,$4,$5,now()+interval '90 seconds') ON CONFLICT (pid) DO UPDATE SET status=EXCLUDED.status,app_id=EXCLUDED.app_id,app_detail=EXCLUDED.app_detail,app_field=EXCLUDED.app_field,updated_at=now(),expires_at=EXCLUDED.expires_at RETURNING updated_at")
        .bind(account.pid).bind(status as i32).bind(&app_id).bind(app_detail).bind(&app_field).fetch_one(&state.db).await {
        Ok(updated_at) => {
            eprintln!("desktop-presence stored pid={} status={} app_id={} updated_at={} expires_in_seconds=90", account.pid, status, app_id, updated_at.timestamp());
            match crate::console::identity(&state.db, account.pid).await {
                Ok(Some(identity)) => {
                    let user_id = identity.baas_user_id.clone();
                    let presence = crate::console::desktop_presence_value(
                        &user_id, status as i32, &app_id, &app_field, updated_at,
                    );
                    match console.publish_presence(&state.db, user_id.clone(), presence).await {
                        Ok(receivers) => eprintln!("desktop-presence broadcast pid={} baas_user_id={} local_receivers={}", account.pid, user_id, receivers),
                        Err(err) => {
                            eprintln!("desktop-presence notification failed pid={} baas_user_id={}: {err}", account.pid, user_id);
                            return error(StatusCode::SERVICE_UNAVAILABLE, "presence delivery unavailable");
                        }
                    }
                }
                Ok(None) => {
                    eprintln!("desktop-presence broadcast skipped pid={} reason=identity_unavailable", account.pid);
                    return error(StatusCode::SERVICE_UNAVAILABLE, "presence identity unavailable");
                }
                Err(err) => {
                    eprintln!("desktop-presence profile lookup failed pid={}: {err}", account.pid);
                    return error(StatusCode::SERVICE_UNAVAILABLE, "presence identity unavailable");
                }
            }
            HttpResponse::NoContent().finish()
        }
        Err(err) => {
            eprintln!("desktop-presence storage failed pid={}: {err}", account.pid);
            error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable")
        }
    }
}
