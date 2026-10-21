use crate::console::routes::RouteContext;
use crate::console::*;

// stub with 304
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    if [
        "bcat-topics-lp1.cdn.nintendo.net",
        "bcat-list-lp1.cdn.nintendo.net",
        "bcat-delivery-lp1.cdn.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(&hostname, name))
        && path.starts_with("/api/nx/v1/")
    {
        return Some(
            HttpResponse::NotModified()
                .insert_header(("X-Organization", "Nintendo"))
                .finish(),
        );
    }
    None
}
