use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "api.hac.lp1.tabiji.srv.nintendo.net")
        && method == Method::GET
        && let Some(application_id) = path.strip_prefix("/console/v1/play_statistics/")
        && application_id.len() == 16
        && application_id.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        let identity = bearer(ctx.request)
            .and_then(|token| ctx.console.verify(token, &baas_issuer()))
            .and_then(|claims| claims.get("sub").and_then(Value::as_str).map(str::to_owned));
        if let Some(user_id) = identity
            && let Ok(Some(identity)) = identity_by_baas(ctx.db, &user_id).await
        {
            let stats: sqlx::Result<(i64, i64, Option<DateTime<Utc>>, Option<DateTime<Utc>>, Option<i32>)> = sqlx::query_as(
                "SELECT count(*)::bigint, coalesce(sum(duration_sec),0)::bigint, min(started_at), max(ended_at), max(acd_index) FROM console_play_histories WHERE pid = $1 AND application_id = $2",
            )
            .bind(identity.pid)
            .bind(application_id.to_ascii_lowercase())
            .fetch_one(ctx.db)
            .await;
            if let Ok((count, duration, first, last, acd_index)) = stats
                && count > 0
            {
                let latest = last.map(|value| value.timestamp()).unwrap_or(0);
                return Some(HttpResponse::Ok().json(json!({
                    "backpressure":{"standard":{"min_interval_sec":900}},
                    "play_statistic":{
                        "application_id":application_id,
                        "device_latest_play_time":latest,
                        "first_play_time":first.map(|value| value.timestamp()).unwrap_or(0),
                        "is_open":true,
                        "latest_acd_index":acd_index.unwrap_or(0),
                        "latest_play_time":latest,
                        "total_play_count":count,
                        "total_play_time":duration
                    }
                })));
            }
        }
        return Some(HttpResponse::Ok().json(json!({
            "backpressure":{"standard":{"min_interval_sec":900}},
            "play_statistic":{
                "application_id":application_id,
                "device_latest_play_time":0,
                "first_play_time":0,
                "is_open":false,
                "latest_acd_index":0,
                "latest_play_time":0,
                "total_play_count":0,
                "total_play_time":0
            }
        })));
    }
    None
}
