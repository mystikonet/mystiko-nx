use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(
    ctx: &RouteContext<'_>,
    caller: &Identity,
    suffix: &str,
) -> Option<HttpResponse> {
    let friend_id = suffix.strip_prefix("friends/")?;
    if friend_id.contains('/')
        || !matches!(*ctx.method, Method::GET | Method::PATCH | Method::DELETE)
    {
        return None;
    }
    Some(friend_detail(ctx.db, caller, friend_id, ctx.method, ctx.body).await)
}
