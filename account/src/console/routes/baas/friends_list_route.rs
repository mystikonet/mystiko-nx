use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(
    ctx: &RouteContext<'_>,
    caller: &Identity,
    suffix: &str,
) -> Option<HttpResponse> {
    if suffix == "friends" && ctx.method == Method::GET {
        let count = ctx
            .request
            .query_string()
            .split('&')
            .find_map(|part| part.strip_prefix("count="))
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(100)
            .clamp(1, 300);
        return Some(friends(ctx.db, caller, count).await);
    }
    None
}
