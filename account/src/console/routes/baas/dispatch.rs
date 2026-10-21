use crate::console::routes::RouteContext;
use crate::console::*;

// well
// it works?
// these dispatchers are always annoying...
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    if matches_host(&hostname, "m-lp1.baas.nintendo.com") || matches_host(&hostname, BAAS_HOST) {
        if let Some(response) = super::certificates::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::application_token::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::users_register_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::users_lookup_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::login_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::federation::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::device_snapshot::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::image_upload_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::device_account_delete::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::user_get_patch::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::push_channel::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::friend_request_send_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::friend_requests_inbox::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::friend_requests_outbox::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::friend_request_detail_route::try_route(ctx).await {
            return Some(response);
        }
        if let Some(response) = super::users_v2::try_route(ctx).await {
            return Some(response);
        }
    }
    None
}
