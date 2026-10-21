use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    if path == "/1.0.0/users" && method == Method::POST {
        return Some(baas_register(db, &console, &request).await);
    }
    None
}
