use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if path == "/2.0.0/friend_requests" && method == Method::POST {
        let Some(caller) = baas_identity(db, &console, &request).await else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        return Some(send_friend_request(db, &caller, &body).await);
    }
    None
}
