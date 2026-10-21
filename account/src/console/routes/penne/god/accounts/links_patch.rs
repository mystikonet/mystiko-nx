use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    let body = ctx.body;
    if matches_host(&hostname, "god.hac.lp1.penne.srv.nintendo.net")
        && method == Method::PATCH
        && let Some(account_id) = path
            .strip_prefix("/v1/accounts/")
            .and_then(|suffix| suffix.strip_suffix("/links"))
    {
        if account_id.len() != 32 || !account_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid account id",
            ));
        }
        if !body.is_empty() && serde_json::from_slice::<Value>(&body).is_err() {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        }
        let linked: sqlx::Result<Option<(String, String)>> = sqlx::query_as(
            "SELECT baas_user_id, device_subject FROM penne_links WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(db)
        .await;
        let (user_id, owner) = match linked {
            Ok(Some(linked)) => linked,
            Ok(None) => {
                return Some(json_error(
                    actix_web::http::StatusCode::NOT_FOUND,
                    "account link not found",
                ));
            }
            Err(_) => {
                return Some(json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "link lookup failed",
                ));
            }
        };
        if (request.headers().contains_key("Authorization")
            || request.headers().contains_key("X-DeviceAuthorization"))
            && device_bearer(&request).is_none()
        {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        }
        if let Some(token) = device_bearer(&request) {
            let Some(claims) = console.verify_dauth_device(token) else {
                return Some(json_error(
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "invalid device token",
                ));
            };
            if claims.get("sub").and_then(Value::as_str) != Some(owner.as_str()) {
                return Some(json_error(
                    actix_web::http::StatusCode::FORBIDDEN,
                    "wrong device",
                ));
            }
        }
        return Some(
            HttpResponse::Ok()
                .content_type("application/json; charset=UTF-8")
                .body(format!("{{\"nsa_id\":\"{user_id}\"}}")),
        );
    }
    None
}
