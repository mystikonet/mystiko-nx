use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    if !matches_host(ctx.hostname, "bvc-hac-lp1.cdn.nintendo.net") {
        return None;
    }
    if ctx.method != Method::HEAD && ctx.method != Method::GET {
        return None;
    }
    let mut parts = ctx.path.trim_start_matches('/').split('-');
    let valid = parts
        .by_ref()
        .take(3)
        .filter(|part| part.parse::<u8>().is_ok())
        .count()
        == 3
        && parts.next().is_none();
    if !valid {
        return None;
    }
    Some(HttpResponse::NotFound().body("Not Found\n"))
}