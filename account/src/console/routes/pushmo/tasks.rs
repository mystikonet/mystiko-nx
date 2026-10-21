use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "pushmo.hac.lp1.eshop.nintendo.net")
        && method == Method::GET
        && path.starts_with("/pushmo/p/")
    {
        return Some( HttpResponse::Ok().json(json!({"format_version":1,"last_modified":Utc::now().timestamp(),"required_system_version":"0","tasks":[]})));
    }
    None
}
