use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let after_users = ctx.path.strip_prefix("/2.0.0/users/")?;
    let caller = match baas_identity(ctx.db, ctx.console, ctx.request).await {
        Some(caller) => caller,
        None => {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        }
    };
    let (user_id, suffix) = after_users.split_once('/')?;
    if user_id != caller.baas_user_id {
        eprintln!(
            "console social user mismatch pid={} requested_user_id={} token_user_id={}",
            caller.pid, user_id, caller.baas_user_id
        );
        return Some(json_error(
            actix_web::http::StatusCode::FORBIDDEN,
            "wrong user",
        ));
    }
    if let Some(response) = super::friends_list_route::try_route(ctx, &caller, suffix).await {
        return Some(response);
    }
    if let Some(response) = super::friend_detail_route_v2::try_route(ctx, &caller, suffix).await {
        return Some(response);
    }
    super::relationships::try_route(ctx, &caller, suffix).await
}
