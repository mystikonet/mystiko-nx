use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    if method == Method::POST && path == "/v1/devices/initialize" {
        return Some(HttpResponse::NoContent().finish());
    }
    None
}
