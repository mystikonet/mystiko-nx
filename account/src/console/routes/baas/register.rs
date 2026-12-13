use crate::console::*;

pub(crate) async fn baas_register(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
) -> HttpResponse {
    let claims = bearer(request).and_then(|token| console.verify(token, &baas_issuer()));
    let valid_application_token = claims.as_ref().is_some_and(|claims| {
        claims.get("typ").and_then(Value::as_str) == Some("token")
            && claims.get("aud").and_then(Value::as_str) == Some(BAAS_AUDIENCE)
            && claims.get("sub").and_then(Value::as_str) == Some(BAAS_AUDIENCE)
            && claims.get("bs:grt").and_then(Value::as_i64) == Some(1)
    });
    if !valid_application_token {
        return json_error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "application token required",
        );
    }
    let did = hex::encode(&Uuid::new_v4().as_bytes()[..8]);
    let baas_user_id = hex::encode(&Uuid::new_v4().as_bytes()[..8]);
    let password = match random_alphanumeric_token(40) {
        Ok(password) => password,
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device creation failed",
            );
        }
    };
    let password_copy = password.clone();
    let password_hash = match web::block(move || hash(password_copy, DEFAULT_COST)).await {
        Ok(Ok(value)) => value,
        _ => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device creation failed",
            );
        }
    };
    if sqlx::query(
        "INSERT INTO console_pending_devices (id,password_hash,baas_user_id) VALUES ($1,$2,$3)",
    )
    .bind(&did)
    .bind(password_hash)
    .bind(&baas_user_id)
    .execute(db)
    .await
    .is_err()
    {
        return json_error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "device creation failed",
        );
    }
    HttpResponse::Created().json(pending_user_object(&baas_user_id, &did, &password))
}
