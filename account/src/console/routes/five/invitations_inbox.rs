use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "app.lp1.five.nintendo.net")
        && method == Method::GET
        && let Some(user_id) = path
            .strip_prefix("/v2/users/")
            .or_else(|| path.strip_prefix("/v1/users/"))
        && let Some(user_id) = user_id.strip_suffix("/invitations/inbox")
        && user_id.len() == 16
        && user_id.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Some(HttpResponse::Ok().json(json!({"count":0,"items":[]})));
    }
    None
}
