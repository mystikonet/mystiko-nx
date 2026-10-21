use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if path == "/connect/1.0.0/authorize" && (method == Method::GET || method == Method::POST) {
        let response = authorize(db, &console, &request, &body).await;
        return Some(response);
    }
    None
}
