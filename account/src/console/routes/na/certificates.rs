use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    if method == Method::GET
        && (path == "/1.0.0/certificates" || path == "/1.0.0/internal_certificates")
    {
        return Some(HttpResponse::Ok().json(console.jwks()));
    }
    None
}
