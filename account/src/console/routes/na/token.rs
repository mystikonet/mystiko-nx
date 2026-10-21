use crate::console::*;

pub(crate) async fn oauth_token(db: &PgPool, console: &ConsoleState, body: &[u8]) -> HttpResponse {
    let fields = form(body);
    let client_id = value(&fields, "client_id");
    if client_id.is_empty() {
        return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid_client");
    }
    let pid: Option<i64> = if value(&fields, "grant_type") == "authorization_code" {
        sqlx::query_scalar("UPDATE console_oauth_codes SET used_at = now() WHERE code_hash = $1 AND client_id = $2 AND redirect_uri = $3 AND used_at IS NULL AND expires_at > now() RETURNING pid")
            .bind(token_hash(value(&fields,"code"))).bind(client_id).bind(value(&fields,"redirect_uri")).fetch_optional(db).await.ok().flatten()
    } else if value(&fields, "grant_type") == "refresh_token" {
        sqlx::query_scalar("SELECT pid FROM console_refresh_tokens WHERE token_hash = $1 AND client_id = $2 AND revoked_at IS NULL AND expires_at > now()")
            .bind(token_hash(value(&fields,"refresh_token"))).bind(client_id).fetch_optional(db).await.ok().flatten()
    } else {
        None
    };
    let Some(pid) = pid else {
        return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid_grant");
    };
    let identity = match identity(db, pid).await {
        Ok(Some(value)) => value,
        _ => return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid_grant"),
    };
    let device_token = value(&fields, "device_authentication_token");
    if !device_token.is_empty() {
        let Some(device_subject) = console
            .verify_dauth_device(device_token)
            .and_then(|claims| claims.get("sub").and_then(Value::as_str).map(str::to_owned))
        else {
            return json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device_authentication_token",
            );
        };
        if sqlx::query("INSERT INTO penne_device_accounts (device_subject, baas_user_id) VALUES ($1, $2) ON CONFLICT (device_subject) DO UPDATE SET baas_user_id = EXCLUDED.baas_user_id, updated_at = now()")
            .bind(device_subject)
            .bind(&identity.baas_user_id)
            .execute(db)
            .await
            .is_err()
        {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device association unavailable",
            );
        }
    }
    let access_token = na_token(console, &identity, "6ffd70c434d303c8", "token");
    if value(&fields, "grant_type") == "refresh_token" {
        return HttpResponse::Ok().json(json!({"access_token":access_token,"token_type":"Bearer","expires_in":900,"scope":["openid","offline","napps","user"]}));
    }
    let refresh_token = random_token(48);
    if sqlx::query("INSERT INTO console_refresh_tokens (token_hash,pid,client_id,expires_at) VALUES ($1,$2,$3,$4)")
        .bind(token_hash(&refresh_token)).bind(pid).bind(client_id).bind(Utc::now()+Duration::days(30)).execute(db).await.is_err() {
        return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,"token unavailable");
    }
    HttpResponse::Ok().json(json!({"access_token":access_token,"token_type":"Bearer","expires_in":900,"id_token":na_token(console,&identity,client_id,"id_token"),"refresh_token":refresh_token,"session_token":random_token(48),"scope":["openid","offline","napps","user"]}))
}
