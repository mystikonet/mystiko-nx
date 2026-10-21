use crate::console::routes::RouteContext;
use crate::console::*;

// todo: debug this, it isnt working
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    if hostname.starts_with("cdn-image-")
        && (hostname.ends_with(".baas.nintendo.com") || hostname.ends_with(".baas.mystiko.ink"))
        && method == Method::GET
        && (path.starts_with("/1/") || path.starts_with("/2/"))
    {
        return Some(image_download(db, path).await);
    }
    None
}
