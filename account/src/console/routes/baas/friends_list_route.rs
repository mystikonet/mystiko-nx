use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(
    ctx: &RouteContext<'_>,
    caller: &Identity,
    suffix: &str,
) -> Option<HttpResponse> {
    if suffix == "friends" && ctx.method == Method::GET {
        return Some(friends(ctx.db, caller).await);
    }
    None
}
