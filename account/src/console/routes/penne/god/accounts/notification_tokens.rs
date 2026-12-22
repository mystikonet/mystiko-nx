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
        let Some(subject) = crate::console::routes::penne::device_token(request)
            .and_then(|token| console.verify_dauth_device(token))
            .and_then(|c| c["sub"].as_str().map(str::to_owned))
        else {
            eprintln!(
                "penne-god notification_tokens rejected account_id={} reason=invalid_device_token",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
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
        let (mut tx, id) =
            match super::super::super::associate(ctx.db, &fields, &subject, true).await {
                Ok(pair) => pair,
                Err(response) => return Some(response),
            };
        let app = fields["application_id"].as_str().unwrap_or_default();
        let mut bytes = [0u8; 18];
        if SysRng.try_fill_bytes(&mut bytes).is_err() {
            return Some(HttpResponse::ServiceUnavailable().finish());
        }
        let token = hex::encode(bytes);
        let stored = sqlx::query(
            "INSERT INTO penne_notification_tokens(token_hash,penne_id,account_id,application_id)
        VALUES($1,$2,$3,$4)",
        )
        .bind(token_hash(&token))
        .bind(id)
        .bind(account_id)
        .bind(app)
        .execute(&mut *tx)
        .await;
        if stored.is_ok() && tx.commit().await.is_err() {
            return Some(HttpResponse::ServiceUnavailable().finish());
        }
        return Some(match stored {
            Ok(r) if r.rows_affected() == 1 => {
                HttpResponse::Ok().json(json!({"notification_token":token}))
            }
            Ok(_) => HttpResponse::Unauthorized().finish(),
            Err(_) => HttpResponse::ServiceUnavailable().finish(),
        });
    }
    None
}
