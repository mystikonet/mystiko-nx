use crate::console::*;

// AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
// this code is horrible. i'm sorry.
pub(crate) async fn route(
    state: web::Data<State>,
    console: web::Data<ConsoleState>,
    request: HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    let hostname = host(&request);
    let penne_route = hostname.contains(".penne.") || request.path().contains("penne_id");
    if penne_route {
        super::penne::log_diagnostics(&request);
        eprintln!(
            "penne-dispatch request host={:?} method={} path={:?} body_bytes={} authorization_present={} device_authorization_present={}",
            hostname,
            request.method(),
            request.path(),
            body.len(),
            request.headers().contains_key("Authorization"),
            request.headers().contains_key("X-DeviceAuthorization")
        );
    }
    let ctx = super::RouteContext {
        hostname: &hostname,
        path: request.path(),
        method: request.method(),
        db: &state.db,
        console: &console,
        request: &request,
        body: &body,
    };
    if let Some(response) = super::bvc::version::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::five::invitations_inbox::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::tabiji::play_histories::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::tabiji::play_statistics::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::conntest::root::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::conntest::download::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::conntest::upload::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::conntest::ip::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::bcat::cdn::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::conntest::time::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::vermillion::dispatch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::znc::token::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::beach::penne_id_register::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::pushmo::tasks::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::savanna::store::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::nso::dispatch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::na::dispatch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::baas::dispatch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::baas::image_download_route::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::capi::memberships::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::val_dispatch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::god::accounts::delete::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::god::penne_ids::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::god::accounts::notification_tokens::try_route(&ctx).await
    {
        return response;
    }
    if let Some(response) = super::penne::god::accounts::links_post::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::god::accounts::links_patch::try_route(&ctx).await {
        return response;
    }
    if let Some(response) = super::penne::god::accounts::links_delete::try_route(&ctx).await {
        return response;
    }
    if penne_route {
        eprintln!(
            "penne-dispatch route missing host={:?} method={} path={:?}",
            hostname,
            request.method(),
            request.path()
        );
    }
    json_error(actix_web::http::StatusCode::NOT_FOUND, "route not found")
}
