use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    if path.ends_with("/qrcode_param") && method == Method::GET {
        return Some(HttpResponse::Ok().json(json!({})));
    }
    None
}
