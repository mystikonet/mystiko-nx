use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let body = ctx.body;
    if path == "/1.0.0/login" && method == Method::POST {
        return Some(baas_login(db, &console, &body, false).await);
    }
    None
}
