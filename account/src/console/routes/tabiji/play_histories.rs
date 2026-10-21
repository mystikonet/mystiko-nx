use crate::console::routes::RouteContext;
use crate::console::*;

// i haven't deployed this yet, mind you. it's untested.
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    if !matches_host(ctx.hostname, "api.hac.lp1.tabiji.srv.nintendo.net")
        || ctx.method != Method::POST
        || ctx.path != "/console/v1/play_histories"
    {
        return None;
    }
    let Some(claims) =
        bearer(ctx.request).and_then(|token| ctx.console.verify(token, &baas_issuer()))
    else {
        return Some(json_error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid account token",
        ));
    };
    let Some(user_id) = claims.get("sub").and_then(Value::as_str) else {
        return Some(json_error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid account token",
        ));
    };
    let Some(identity) = identity_by_baas(ctx.db, user_id).await.ok().flatten() else {
        return Some(json_error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "account not linked",
        ));
    };
    let Ok(body) = serde_json::from_slice::<Value>(ctx.body) else {
        return Some(json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid JSON body",
        ));
    };
    let Some(histories) = body.get("play_histories").and_then(Value::as_array) else {
        return Some(json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "play histories required",
        ));
    };
    if histories.len() > 64 {
        return Some(json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "too many play histories",
        ));
    }
    let mut transaction = match ctx.db.begin().await {
        Ok(value) => value,
        Err(_) => {
            return Some(json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "play history unavailable",
            ));
        }
    };
    let mut accepted = 0;
    let mut rejected = Vec::new();
    for (index, history) in histories.iter().enumerate() {
        let app_id = history
            .pointer("/title/application_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let session_id = history
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let start = history
            .pointer("/started_at/network_clock_sec")
            .and_then(Value::as_i64);
        let end = history
            .pointer("/ended_at/network_clock_sec")
            .and_then(Value::as_i64);
        let duration = history.get("duration_sec").and_then(Value::as_i64);
        if app_id.len() != 16
            || !app_id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || session_id.is_empty()
            || start.is_none()
            || end.is_none()
            || duration.is_none()
        {
            rejected.push(json!({"index":index,"reason":"invalid play history"}));
            continue;
        }
        let Some(started_at) = DateTime::<Utc>::from_timestamp(start.unwrap(), 0) else {
            rejected.push(json!({"index":index,"reason":"invalid start time"}));
            continue;
        };
        let Some(ended_at) = DateTime::<Utc>::from_timestamp(end.unwrap(), 0) else {
            rejected.push(json!({"index":index,"reason":"invalid end time"}));
            continue;
        };
        let result = sqlx::query("INSERT INTO console_play_histories (pid, session_id, application_id, acd_index, duration_sec, started_at, ended_at) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (pid, session_id) DO NOTHING")
            .bind(identity.pid).bind(session_id).bind(app_id.to_ascii_lowercase())
            .bind(history.pointer("/title/acd_index").and_then(Value::as_i64).unwrap_or(0) as i32)
            .bind(duration.unwrap().max(0)).bind(started_at).bind(ended_at)
            .execute(&mut *transaction).await;
        if result.is_err() {
            return Some(json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "play history unavailable",
            ));
        }
        accepted += 1;
    }
    if transaction.commit().await.is_err() {
        return Some(json_error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "play history unavailable",
        ));
    }
    let rows: sqlx::Result<Vec<(String, i64, i64, DateTime<Utc>, DateTime<Utc>)>> = sqlx::query_as(
        "SELECT application_id, count(*)::bigint, coalesce(sum(duration_sec), 0)::bigint, min(started_at), max(ended_at) FROM console_play_histories WHERE pid = $1 GROUP BY application_id ORDER BY max(ended_at) DESC LIMIT 64",
    )
    .bind(identity.pid)
    .fetch_all(ctx.db)
    .await;
    if let Ok(rows) = rows {
        let log: Vec<Value> = rows
            .into_iter()
            .map(|(app_id, count, duration, first, last)| {
                // i still don't know how group IDs work.
                let group_id = if app_id == "0100f8f0000a2000" {
                    "01003c700009c000"
                } else {
                    app_id.as_str()
                };
                json!({
                    "appInfo:appId":app_id,"appInfo:presenceGroupId":group_id,
                    "totalPlayCount":count,"totalPlayTime":duration,
                    "firstPlayedAt":first.timestamp(),"lastPlayedAt":last.timestamp()
                })
            })
            .collect();
        if let Err(err) = sqlx::query("UPDATE console_profiles SET play_log = $1 WHERE pid = $2")
            .bind(Value::Array(log).to_string())
            .bind(identity.pid)
            .execute(ctx.db)
            .await
        {
            eprintln!("tabiji play log update failed pid={}: {err}", identity.pid);
        }
    }
    Some(HttpResponse::Ok().json(json!({
        "accepted_item_count":accepted,
        "backpressure":{"catchup":{"max_play_histories_count":64,"min_interval_sec":1800},"standard":{"max_play_histories_count":32,"min_interval_sec":900}},
        "rejected_items":rejected
    })))
}
