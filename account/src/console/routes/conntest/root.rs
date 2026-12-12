use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let is_conntest = [
        "ctest.cdn.nintendo.net",
        "conntest.nintendowifi.net",
        "ctest.srv.nintendo.net",
        "ctest.p01.ctest.srv.nintendo.net",
        "ctest-ipv6.p01.ctest.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(hostname, name));
    if is_conntest && method == Method::GET && path == "/" {
        return Some(
            HttpResponse::Ok()
                .insert_header(("X-Organization", "Nintendo"))
                .insert_header(("Pragma", "no-cache"))
                .insert_header((
                    "Expires",
                    Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string(),
                ))
                .content_type("text/plain")
                .body("ok"),
        );
    }
    None
}
