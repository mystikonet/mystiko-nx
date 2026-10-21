use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "beach.hac.lp1.eshop.nintendo.net")
        && method == Method::POST
        && path.contains("/penne_id/register")
    {
        eprintln!(
            "penne-beach register accepted path={} body_bytes={} device_authorization_present={}",
            path,
            ctx.body.len(),
            ctx.request.headers().contains_key("X-DeviceAuthorization")
        );
        return Some(HttpResponse::Ok().finish());
    }
    None
}
