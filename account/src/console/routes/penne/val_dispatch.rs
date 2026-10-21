use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    if matches_host(&hostname, "val.hac.lp1.penne.srv.nintendo.net") {
        eprintln!(
            "penne-val request host={} method={} path={}",
            hostname, ctx.method, ctx.path
        );
        if let Some(response) = super::frontlines::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::login_tickets::try_route(ctx).await {
            return Some(response);
        }
        eprintln!(
            "penne-val route missing method={} path={}",
            ctx.method, ctx.path
        );
    }
    None
}
