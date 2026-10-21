use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if path == "/1.0.0/image_upload" && method == Method::POST {
        return Some(image_upload(db, &console, &request, &body).await);
    }
    None
}
