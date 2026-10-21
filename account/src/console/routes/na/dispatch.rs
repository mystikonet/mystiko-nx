use crate::console::routes::RouteContext;
use crate::console::*;

// another dispatcher...
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    if matches_host(&hostname, "accounts.nintendo.com")
        || matches_host(&hostname, "api.accounts.nintendo.com")
    {
        if let Some(response) = super::certificates::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::authorize_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::token_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::profile_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::qrcode_param::try_route(ctx).await {
            return Some(response);
        }
    }
    None
}
