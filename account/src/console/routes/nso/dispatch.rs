use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    if ["lp1.nso.nintendo.net", "fw-api.lp1.nso.nintendo.net"]
        .iter()
        .any(|name| matches_host(&hostname, name))
    {
        if let Some(response) = super::profile::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::icon_collection::try_route(ctx).await {
            return Some(response);
        }
    }
    None
}
