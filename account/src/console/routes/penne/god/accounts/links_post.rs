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
        && method == Method::POST
        && path.starts_with("/v1/accounts/")
        && path.ends_with("/links")
    {
        let account_id = path
            .trim_start_matches("/v1/accounts/")
            .trim_end_matches("/links");
        eprintln!(
            "penne-god links post account_id={} body_bytes={} authorization_present={}",
            account_id,
            body.len(),
            request.headers().contains_key("Authorization")
        );
        if account_id.len() != 32 || !account_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            eprintln!("penne-god links post rejected reason=invalid_account_id");
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid account id",
            ));
        }
        if console.dauth_public_key.is_none() {
            eprintln!(
                "penne-god links post rejected account_id={} reason=dauth_key_unconfigured",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                "dauth public key not configured",
            ));
        }
        let Some(device_claims) = crate::console::routes::penne::device_token(&request)
            .and_then(|token| console.verify_dauth_device(token))
        else {
            eprintln!(
                "penne-god links post rejected account_id={} reason=invalid_device_token",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let Ok(fields) = serde_json::from_slice::<Value>(&body) else {
            eprintln!(
                "penne-god links post rejected account_id={} reason=invalid_json",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        };
        let Some(penne_id) = fields["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| fields["penne_id"].as_str())
        else {
            eprintln!(
                "penne-god links post rejected account_id={} reason=missing_penne_id",
                account_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "penne_id required",
            ));
        };
        if penne_id.is_empty() {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} reason=empty_fields",
                account_id, penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "missing link fields",
            ));
        }
        let Some(claims) = fields
            .get("nsa_id_token")
            .and_then(Value::as_str)
            .and_then(|token| console.verify(token, &baas_issuer()))
        else {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} reason=invalid_nsa_id_token",
                account_id, penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid nsa_id_token",
            ));
        };
        let Some(user_id) = claims.get("sub").and_then(Value::as_str) else {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} reason=missing_baas_user",
                account_id, penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid nsa_id_token",
            ));
        };
        let Some(device_id) = claims.get("bs:did").and_then(Value::as_str) else {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} reason=missing_baas_device",
                account_id, penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid nsa_id_token",
            ));
        };
        if claims.get("typ").and_then(Value::as_str) != Some("id_token")
            || claims.get("aud").and_then(Value::as_str) != Some(BAAS_AUDIENCE)
            || !baas_device_matches(db, user_id, device_id).await
        {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} user={} reason=invalid_baas_device",
                account_id, penne_id, user_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid nsa_id_token",
            ));
        }
        let Some(device_subject) = device_claims.get("sub").and_then(Value::as_str) else {
            eprintln!(
                "penne-god links post rejected account_id={} penne_id={} reason=missing_device_subject",
                account_id, penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let (mut tx, penne_id) =
            match super::super::super::associate(db, &fields, device_subject, true).await {
                Ok(pair) => pair,
                Err(response) => return Some(response),
            };
        let stored=sqlx::query("INSERT INTO penne_links(account_id,baas_user_id,device_subject,penne_id,password_hash)
            SELECT $1,$2,device_subject,penne_id,password_hash FROM penne_registrations WHERE penne_id=$3
            ON CONFLICT(account_id) DO UPDATE SET baas_user_id=excluded.baas_user_id,penne_id=excluded.penne_id,password_hash=excluded.password_hash
            WHERE penne_links.device_subject=excluded.device_subject")
            .bind(account_id).bind(user_id).bind(&penne_id).execute(&mut *tx).await;
        match stored {
            Ok(result) if result.rows_affected() > 0 => {
                if tx.commit().await.is_err() {
                    return Some(HttpResponse::ServiceUnavailable().finish());
                }
                eprintln!(
                    "penne-god links post stored account_id={} penne_id={} user={} device_subject={}",
                    account_id, penne_id, user_id, device_subject
                );
            }
            Ok(_) => {
                drop(tx);
                let existing: sqlx::Result<Option<(String, String, Option<String>)>> = sqlx::query_as(
                    "SELECT baas_user_id, device_subject, penne_id FROM penne_links WHERE account_id = $1",
                )
                .bind(account_id)
                .fetch_optional(db)
                .await;
                match existing {
                    Ok(Some((existing_user, existing_device, existing_penne))) => eprintln!(
                        "penne-god links post conflict details account_id={} same_user={} same_device={} same_penne_id={}",
                        account_id,
                        existing_user == user_id,
                        existing_device == device_subject,
                        existing_penne.as_deref() == Some(penne_id.as_str())
                    ),
                    Ok(None) => eprintln!(
                        "penne-god links post conflict details account_id={} reason=existing_link_missing",
                        account_id
                    ),
                    Err(err) => eprintln!(
                        "penne-god links post conflict lookup failed account_id={}: {err}",
                        account_id
                    ),
                }
                eprintln!(
                    "penne-god links post rejected account_id={} penne_id={} user={} reason=account_link_conflict",
                    account_id, penne_id, user_id
                );
                return Some(json_error(
                    actix_web::http::StatusCode::CONFLICT,
                    "account link conflict",
                ));
            }
            Err(err) => {
                eprintln!(
                    "penne-god links post storage failed account_id={} penne_id={} user={}: {err}",
                    account_id, penne_id, user_id
                );
                return Some(json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "link storage failed",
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
