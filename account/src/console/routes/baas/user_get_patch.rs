use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if let Some(user_id) = path.strip_prefix("/1.0.0/users/")
        && !user_id.contains('/')
        && (method == Method::GET || method == Method::PATCH)
    {
        return Some(baas_user(db, &console, &request, &body, user_id).await);
    }
    None
}
