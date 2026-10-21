use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let path = ctx.path;
    let method = ctx.method;
    let now = Utc::now().timestamp();
    let frontline = "fro-4.hac.lp1.penne.srv.nintendo.net";
    if method == Method::POST && path == "/v1/login_tickets" {
        let Ok(fields) = serde_json::from_slice::<Value>(ctx.body) else {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "invalid JSON body",
            ));
        };
        let Some(penne_id) = fields.get("id").and_then(Value::as_str) else {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "penne id required",
            ));
        };
        let Some(password) = fields.get("password").and_then(Value::as_str) else {
            return Some(json_error(
                actix_web::http::StatusCode::BAD_REQUEST,
                "password required",
            ));
        };
        let linked: sqlx::Result<Option<(String, Vec<u8>)>> = sqlx::query_as(
            "SELECT baas_user_id, password_hash FROM penne_links WHERE penne_id = $1",
        )
        .bind(penne_id)
        .fetch_optional(ctx.db)
        .await;
        let user_id = match linked {
            Ok(Some((user_id, stored_hash)))
                if bool::from(
                    stored_hash
                        .as_slice()
                        .ct_eq(token_hash(password).as_slice()),
                ) =>
            {
                user_id
            }
            Ok(_) => {
                return Some(json_error(
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "invalid penne credentials",
                ));
            }
            Err(err) => {
                eprintln!("penne login lookup failed: {err}");
                return Some(json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "penne unavailable",
                ));
            }
        };
        let mut bytes = [0_u8; 116];
        OsRng.fill_bytes(&mut bytes);
        let ticket = URL_SAFE.encode(bytes);
        if let Err(err) = sqlx::query("DELETE FROM penne_tickets WHERE expires_at <= now()")
            .execute(ctx.db)
            .await
        {
            eprintln!("penne ticket cleanup failed: {err}");
        }
        if let Err(err) = sqlx::query("INSERT INTO penne_tickets (ticket_hash, penne_id, baas_user_id, expires_at) VALUES ($1, $2, $3, now() + interval '4 days')")
            .bind(token_hash(&ticket)).bind(penne_id).bind(user_id).execute(ctx.db).await
        {
            eprintln!("penne ticket storage failed: {err}");
            return Some(json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, "penne unavailable"));
        }
        return Some(HttpResponse::Ok().json(json!({
            "expires_at":now+345600,
            "frontline_fqdn":frontline,
            "issued_at":now,
            "persistent_connection_params_simple":penne_connection_params(),
            "ticket":ticket
        })));
    }
    None
}
