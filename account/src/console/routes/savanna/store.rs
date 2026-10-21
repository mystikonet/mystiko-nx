use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if [
        "hac.lp1.savanna.srv.nintendo.net",
        "wb.lp1.savanna.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(&hostname, name))
        && method == Method::GET
        && (path == "/" || path == "/top" || path.starts_with("/index"))
    {
        return Some( HttpResponse::Ok().content_type("text/html; charset=utf-8").body("<!doctype html><html><head><title>savanna</title></head><body><p>eshop</p></body></html>"));
    }
    None
}