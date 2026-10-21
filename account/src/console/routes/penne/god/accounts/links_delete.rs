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
        && path.starts_with("/v1/accounts/")
        && path.ends_with("/links")
    {
        let account_id = path
            .trim_start_matches("/v1/accounts/")
            .trim_end_matches("/links");
        if account_id.len() != 32 || !account_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid account id",
            ));
        }
        if let Some(device_claims) =
            device_bearer(&request).and_then(|token| console.verify_dauth_device(token))
        {
            let device_subject = device_claims
                .get("sub")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let linked: sqlx::Result<Option<(String,)>> = sqlx::query_as("SELECT baas_user_id FROM penne_links WHERE account_id = $1 AND device_subject = $2")
                .bind(account_id).bind(device_subject).fetch_optional(db).await;
            let user_id = match linked {
                Ok(Some((user_id,))) => Some(user_id),
                Ok(None) => match sqlx::query_scalar::<_, String>(
                    "SELECT baas_user_id FROM penne_device_accounts WHERE device_subject = $1",
                )
                .bind(device_subject)
                .fetch_optional(db)
                .await
                {
                    Ok(user_id) => user_id,
                    Err(_) => {
                        return Some(json_error(
                            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                            "link lookup failed",
                        ));
                    }
                },
                Err(_) => {
                    return Some(json_error(
                        actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                        "link lookup failed",
                    ));
                }
            };
            return Some(match user_id {
                Some(user_id) => HttpResponse::Ok()
                    .content_type("application/json; charset=UTF-8")
                    .body(format!("{{\"nsa_id\":\"{user_id}\"}}")),
                None => json_error(
                    actix_web::http::StatusCode::NOT_FOUND,
                    "account link not found",
                ),
            });
        }
        let Some(claims) = bearer(&request).and_then(|token| {
            console
                .verify(token, NA_ISSUER)
                .or_else(|| console.verify(token, &baas_issuer()))
        }) else {
            eprintln!(
                "penne-link-delete unauthorized authorization={} device_authorization={}",
                request.headers().contains_key("Authorization"),
                request.headers().contains_key("X-DeviceAuthorization")
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ));
        };
        let sub = claims
            .get("sub")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let owner = identity_by_na(db, sub)
            .await
            .ok()
            .flatten()
            .or(identity_by_baas(db, sub).await.ok().flatten());
        let Some(owner) = owner else {
            return Some(json_error(
                actix_web::http::StatusCode::NOT_FOUND,
                "account not found",
            ));
        };
        return Some(
            HttpResponse::Ok()
                .content_type("application/json; charset=UTF-8")
                .body(format!("{{\"nsa_id\":\"{}\"}}", owner.baas_user_id)),
        );
    }
    None
}
