use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    if matches_host(&hostname, "god.hac.lp1.penne.srv.nintendo.net")
        && method == Method::POST
        && path == "/v1/penne_ids"
    {
        eprintln!("penne-god penne_ids request host={hostname}");
        if console.dauth_public_key.is_none() {
            eprintln!("penne-god penne_ids rejected reason=dauth_key_unconfigured");
            return Some(json_error(
                actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                "dauth public key not configured",
            ));
        }
        if device_bearer(&request)
            .and_then(|token| console.verify_dauth_device(token))
            .is_none()
        {
            eprintln!("penne-god penne_ids rejected reason=invalid_device_token");
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        }
        let penne_id = format!("p{}", hex::encode(Uuid::new_v4().as_bytes()));
        eprintln!("penne-god penne_ids generated penne_id={penne_id} credentials_persisted=false");
        return Some(HttpResponse::Ok().json(json!({
            "id":penne_id,
            "password":hex::encode(Uuid::new_v4().as_bytes())
        })));
    }
    None
}
