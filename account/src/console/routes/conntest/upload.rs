use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    if [
        "ctest-ul-lp1.cdn.nintendo.net",
        // switch 1 also uses this for some reason??
        "ctest-ul.p01.lp1.ctest.srv.nintendo.net",
    ]
    .iter()
    .any(|name| matches_host(ctx.hostname, name))
        && ctx.method == Method::POST
        && ctx.path == "/1m"
    {
        return Some(
            HttpResponse::Ok()
                .insert_header(("Accept-Ranges", "bytes"))
                .insert_header(("Pragma", "no-cache"))
                .finish(),
        );
    }
    None
}