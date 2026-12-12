use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if [
        "api.hac.lp1.ctest.srv.nintendo.net",
        "api.p01.lp1.ctest.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(&hostname, name))
        && method == Method::GET
        && path == "/v1/time"
    {
        return Some(HttpResponse::Ok().json(json!({
            "unixtime": Utc::now().timestamp_millis().to_string()
        })));
    }
    None
}
