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
