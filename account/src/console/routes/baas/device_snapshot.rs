use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if path == "/1.0.0/devices/snapshot" && method == Method::POST {
        let claims = bearer(&request).and_then(|token| console.verify(token, &baas_issuer()));
        let valid_token = claims.as_ref().is_some_and(|claims| {
            claims.get("typ").and_then(Value::as_str) == Some("token")
                && claims.get("aud").and_then(Value::as_str) == Some(BAAS_AUDIENCE)
                && matches!(claims.get("bs:grt").and_then(Value::as_i64), Some(1 | 2))
                && (claims.get("bs:grt").and_then(Value::as_i64) == Some(2)
                    || claims.get("sub").and_then(Value::as_str) == Some(BAAS_AUDIENCE))
        });
        if !valid_token {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        }
        let ids: Value = serde_json::from_slice(&body).unwrap_or_default();
        return Some( HttpResponse::Ok().json(json!({"persistentUserIds":ids.get("userIds").cloned().unwrap_or(json!([])),"deletedUserIds":[]})));
    }
    None
}
