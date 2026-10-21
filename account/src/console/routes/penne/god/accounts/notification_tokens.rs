use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if matches_host(&hostname, "god.hac.lp1.penne.srv.nintendo.net")
        && method == Method::POST
        && path.starts_with("/v1/accounts/")
        && path.ends_with("/notification_tokens")
    {
        let account_id = path
            .trim_start_matches("/v1/accounts/")
            .trim_end_matches("/notification_tokens");
        eprintln!(
            "penne-god notification_tokens request account_id={} body_bytes={}",
            account_id,
            body.len()
        );
        if account_id.len() != 32 || !account_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            eprintln!("penne-god notification_tokens rejected reason=invalid_account_id");
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid account id",
            ));
        }
        if console.dauth_public_key.is_none() {
            eprintln!(
                "penne-god notification_tokens rejected account_id={} reason=dauth_key_unconfigured",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                "dauth public key not configured",
            ));
        }
        if device_bearer(&request)
            .and_then(|token| console.verify_dauth_device(token))
            .is_none()
        {
            eprintln!(
                "penne-god notification_tokens rejected account_id={} reason=invalid_device_token",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        }
        let Ok(fields) = serde_json::from_slice::<Value>(&body) else {
            eprintln!(
                "penne-god notification_tokens rejected account_id={} reason=invalid_json",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        };
        if fields
            .get("id")
            .or_else(|| fields.get("penne_id"))
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
            || fields
                .get("application_id")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        {
            eprintln!(
                "penne-god notification_tokens rejected account_id={} reason=missing_fields",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "missing notification fields",
            ));
        }
        eprintln!(
            "penne-god notification_tokens issued account_id={} penne_id={} application_id={}",
            account_id,
            fields
                .get("id")
                .or_else(|| fields.get("penne_id"))
                .and_then(Value::as_str)
                .unwrap_or(""),
            fields
                .get("application_id")
                .and_then(Value::as_str)
                .unwrap_or("")
        );
        return Some(HttpResponse::Ok().json(json!({"notification_token":console.npns_token})));
    }
    None
}
