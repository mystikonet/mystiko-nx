use crate::console::routes::RouteContext;
use crate::console::*;

// *pretty* sure the switch uses this for NAT
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    if [
        "api.hac.lp1.ctest.srv.nintendo.net",
        "api.p01.lp1.ctest.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(ctx.hostname, name))
        && ctx.method == Method::GET
        && ctx.path == "/v1/ip"
    {
        let ip = super::client_ip(ctx.request);
        return Some(HttpResponse::Ok().json(json!({"global_ip": ip})));
    }
    None
}