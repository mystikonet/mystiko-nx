use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    if matches_host(&hostname, "gw.hac.lp1.vermillion.srv.nintendo.net") {
        if let Some(response) = super::initialize::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::device_id::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::account_config::try_route(ctx).await {
            return Some(response);
        }
    }
    None
}
