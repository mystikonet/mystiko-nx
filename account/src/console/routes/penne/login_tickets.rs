use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let now = Utc::now().timestamp();
    let frontline = super::frontline();
    if method == Method::POST && path == "/v1/login_tickets" {
        eprintln!(
            "penne-val login_tickets request body_bytes={} authorization_present={}",
            ctx.body.len(),
            ctx.request.headers().contains_key("Authorization")
        );
        let Ok(fields) = serde_json::from_slice::<Value>(ctx.body) else {
            eprintln!("penne-val login_tickets rejected reason=invalid_json");
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        };
        let Some(penne_id) = fields
            .get("id")
            .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()))
            .or_else(|| fields.get("penne_id"))
            .and_then(Value::as_str)
        else {
            eprintln!("penne-val login_tickets rejected reason=missing_id");
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "penne id required",
            ));
        };
        let Some(device_subject) = crate::console::routes::penne::device_token(ctx.request)
            .and_then(|token| ctx.console.verify_dauth_device(token))
            .and_then(|claims| claims.get("sub").and_then(Value::as_str).map(str::to_owned))
        else {
            eprintln!(
                "penne-val login_tickets rejected penne_id={} reason=invalid_device_token",
                penne_id
            );
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let (mut tx, _) = match super::associate(ctx.db, &fields, &device_subject, false).await {
            Ok(pair) => pair,
            Err(response) => return Some(response),
        };
        let user_id = match sqlx::query_scalar::<_, String>(
            "SELECT baas_user_id FROM penne_links WHERE penne_id=$1 AND device_subject=$2 ORDER BY created_at LIMIT 1",
        ).bind(penne_id).bind(&device_subject).fetch_optional(&mut *tx).await {
            Ok(user) => user.unwrap_or_default(),
            Err(_) => return Some(HttpResponse::ServiceUnavailable().finish()),
        };
        let mut bytes = [0_u8; 32];
        if SysRng.try_fill_bytes(&mut bytes).is_err() {
            return Some(HttpResponse::ServiceUnavailable().finish());
        }
        let ticket = hex::encode(bytes);
        if sqlx::query(
            "WITH expired AS (DELETE FROM penne_notification_tokens WHERE expires_at<=now()),
             stale AS (DELETE FROM penne_outbox o WHERE expires_at<=now() AND NOT EXISTS(
                SELECT FROM penne_receipts r WHERE r.recipient_pid=o.recipient_pid AND r.id=o.id
                AND r.delivered_at>now()-interval '24 hours'))
             DELETE FROM penne_tickets WHERE expires_at<=now()",
        )
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return Some(HttpResponse::ServiceUnavailable().finish());
        }
        if let Err(err) = sqlx::query("INSERT INTO penne_tickets (ticket_hash, penne_id, baas_user_id, device_subject, expires_at, client_device_id) VALUES ($1, $2, $3, $4, now() + interval '4 days', $5)")
            .bind(token_hash(&ticket)).bind(penne_id).bind(&user_id).bind(&device_subject).bind(super::client_device_id(ctx.request)).execute(&mut *tx).await
        {
            eprintln!("penne-val login_tickets storage failed penne_id={} user={}: {err}", penne_id, user_id);
            return Some(json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "penne unavailable"));
        }
        if tx.commit().await.is_err() {
            return Some(HttpResponse::ServiceUnavailable().finish());
        }
        eprintln!(
            "penne-val login_tickets issued penne_id={} user={} frontline={} expires_at={}",
            penne_id,
            user_id,
            frontline,
            now + 345600
        );
        return Some(
            HttpResponse::Ok()
                .insert_header(("X-LoginTicket-TTL", "345600"))
                .json(json!({
                    "expires_at":now+345600,
                    "frontline_fqdn":frontline,
                    "issued_at":now,
                    "persistent_connection_params_simple":penne_connection_params(),
                    "ticket":ticket
                })),
        );
    }
    None
}
