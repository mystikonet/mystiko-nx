use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    if matches_host(&hostname, "capi.lp1.op2.nintendo.net")
        && method == Method::GET
        && let Some(user_id) = path
            .strip_prefix("/v1/users/")
            .and_then(|suffix| suffix.strip_suffix("/memberships"))
        && user_id.len() == 16
        && user_id.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        let now = Utc::now().timestamp();
        return Some( HttpResponse::Ok().json(json!({"count":2,"total":2,"items":[{"context":"ex","membership":{"active":true},"user_id":user_id},{"context":"default","membership":{"active":true,"expires_at":now+31_536_000},"user_id":user_id}]})));
    }
    None
}
