use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    if path.ends_with("/friend_requests/outbox") && method == Method::GET {
        let Some(caller) = baas_identity(db, &console, &request).await else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        return Some(friend_requests(db, &caller, false).await);
    }
    None
}
