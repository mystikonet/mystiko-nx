use crate::console::routes::RouteContext;
use crate::console::*;

// todo: debug this since sometimes account linking fails with this
pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let body = ctx.body;
    if path.starts_with("/1.0.0/push_channels/") && method == Method::PUT {
        let segments: Vec<_> = path.trim_matches('/').split('/').collect();
        if segments.len() != 4 || !baas_device_matches(db, segments[2], segments[3]).await {
            return Some(json_error(
                actix_web::http::StatusCode::NOT_FOUND,
                "user device not found",
            ));
        }
        let Ok(fields) = serde_json::from_slice::<Value>(&body) else {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        };
        let Some(device_token) = fields.get("deviceToken").and_then(Value::as_str) else {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "deviceToken required",
            ));
        };
        if fields.get("service").and_then(Value::as_str) != Some("npns")
            || !bool::from(device_token.as_bytes().ct_eq(console.npns_token.as_bytes()))
        {
            return Some(json_error(
                actix_web::http::StatusCode::FORBIDDEN,
                "invalid NPNS token",
            ));
        }
        let now = Utc::now().timestamp();
        return Some( HttpResponse::Ok().json(json!({"userId":segments[2],"deviceAccountId":segments[3],"service":"npns","deviceToken":console.npns_token,"createdAt":now,"updatedAt":now,"deviceAttributes":{},"userAttributes":{}})));
    }
    None
}
