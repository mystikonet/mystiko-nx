use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let db = ctx.db;
    let console = ctx.console;
    let request = ctx.request;
    if method == Method::DELETE
        && let Some(after_user) = path.strip_prefix("/1.0.0/users/")
        && let Some((user_id, device_id)) = after_user.split_once("/device_accounts/")
    {
        if [user_id, device_id]
            .iter()
            .any(|value| value.len() != 16 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid device account path",
            ));
        }
        let Some(claims) = bearer(&request).and_then(|token| console.verify(token, &baas_issuer()))
        else {
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        if claims.get("typ").and_then(Value::as_str) != Some("token")
            || claims.get("aud").and_then(Value::as_str) != Some(BAAS_AUDIENCE)
            || claims.get("bs:grt").and_then(Value::as_i64) != Some(2)
            || claims.get("sub").and_then(Value::as_str) != Some(user_id)
            || claims.get("bs:did").and_then(Value::as_str) != Some(device_id)
        {
            return Some(json_error(
                actix_web::http::StatusCode::FORBIDDEN,
                "device token does not match path",
            ));
        }
        let pending =
            sqlx::query("DELETE FROM console_pending_devices WHERE id = $1 AND baas_user_id = $2")
                .bind(device_id)
                .bind(user_id)
                .execute(db)
                .await;
        let Ok(pending) = pending else {
            return Some(json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device cleanup failed",
            ));
        };
        if pending.rows_affected() > 0 {
            return Some(HttpResponse::NoContent().finish());
        }
        let owner: sqlx::Result<Option<(i64, String)>> = sqlx::query_as("SELECT d.pid, p.baas_user_id FROM console_devices d JOIN console_profiles p ON p.pid = d.pid WHERE d.id = $1")
                .bind(device_id).fetch_optional(db).await;
        let owner = match owner {
            Ok(owner) => owner,
            Err(_) => {
                return Some(json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "device cleanup failed",
                ));
            }
        };
        if let Some((pid, owner_user_id)) = owner
            && owner_user_id == user_id
            && sqlx::query("DELETE FROM console_devices WHERE id = $1 AND pid = $2")
                .bind(device_id)
                .bind(pid)
                .execute(db)
                .await
                .is_err()
        {
            return Some(json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device cleanup failed",
            ));
        }
        return Some(HttpResponse::NoContent().finish());
    }
    None
}
