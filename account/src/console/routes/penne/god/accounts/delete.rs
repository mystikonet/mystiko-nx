use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    if matches_host(&hostname, "god.hac.lp1.penne.srv.nintendo.net")
        && method == Method::DELETE
        && let Some(account_id) = path.strip_prefix("/v1/accounts/")
        && !account_id.contains('/')
    {
        if account_id.len() != 32 || !account_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid account id",
            ));
        }
        if console.dauth_public_key.is_none() {
            return Some(json_error(
                actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                "dauth public key not configured",
            ));
        }
        let Some(claims) =
            device_bearer(&request).and_then(|token| console.verify_dauth_device(token))
        else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let Some(device_subject) = claims.get("sub").and_then(Value::as_str) else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let linked: sqlx::Result<Option<(String,)>> =
            sqlx::query_as("SELECT device_subject FROM penne_links WHERE account_id = $1")
                .bind(account_id)
                .fetch_optional(db)
                .await;
        match linked {
            Ok(Some((owner,))) if owner != device_subject => {
                return Some(json_error(
                    actix_web::http::StatusCode::FORBIDDEN,
                    "wrong device",
                ));
            }
            Err(_) => {
                return Some(json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "account cleanup failed",
                ));
            }
            _ => {}
        }
        let fields: Value = serde_json::from_slice(ctx.body).unwrap_or_default();
        let id = fields["id"]
            .as_str()
            .filter(|v| !v.is_empty())
            .or_else(|| fields["penne_id"].as_str());
        if sqlx::query("WITH retired AS (
            UPDATE penne_registrations SET revoked_at=now() WHERE device_subject=$2 AND revoked_at IS NULL
            AND penne_id=coalesce($3,(SELECT penne_id FROM penne_links WHERE account_id=$1 AND device_subject=$2)))
            DELETE FROM penne_links WHERE account_id=$1 AND device_subject=$2 AND penne_id IS NULL")
            .bind(account_id).bind(device_subject).bind(id)
            .execute(db).await
            .is_err()
        {
            return Some(json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "account cleanup failed",
            ));
        }
        return Some(
            HttpResponse::Ok()
                .content_type("application/json; charset=UTF-8")
                .body("{\"result\": \"ok\"}"),
        );
    }
    None
}
