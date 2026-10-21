use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    if path == "/" || path.starts_with("/icon-collection") {
        return Some( HttpResponse::Ok().content_type("text/html; charset=utf-8").body("<!doctype html><html><head><title>test</title></head><body><p>icon test</p></body></html>"));
    }
    None
}
