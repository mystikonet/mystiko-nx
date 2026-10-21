use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if let Some(id) = path.strip_prefix("/2.0.0/friend_requests/")
        && (method == Method::GET || method == Method::PATCH)
    {
        let Some(caller) = baas_identity(db, &console, &request).await else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        return Some(friend_request_detail(db, &caller, id, &request, &body).await);
    }
    None
}
