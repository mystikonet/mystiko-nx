use crate::console::*;

pub(crate) async fn baas_user(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
    body: &[u8],
    user_id: &str,
) -> HttpResponse {
    let Some(caller) = baas_identity(db, console, request).await else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "token required");
    };
    if caller.baas_user_id != user_id {
        return json_error(actix_web::http::StatusCode::FORBIDDEN, "wrong user");
    }
    let did = console
        .verify(bearer(request).unwrap_or_default(), &baas_issuer())
        .and_then(|claims| {
            claims
                .get("bs:did")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if request.method() == Method::PATCH {
        let Ok(operations) = serde_json::from_slice::<Vec<Value>>(body) else {
            return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid patch");
        };
        for operation in operations {
            let path = operation
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let value = operation
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if value.len() > 65536 {
                return json_error(
                    actix_web::http::StatusCode::PAYLOAD_TOO_LARGE,
                    "profile field too large",
                );
            }
            if path == "/thumbnailUrl" {
                let Some(image_id) = caller.avatar_id.as_deref() else {
                    return json_error(
                        actix_web::http::StatusCode::BAD_REQUEST,
                        "image not uploaded",
                    );
                };
                let url = format!("https://cdn-image-{BAAS_HOST}/1/{image_id}");
                if value != url {
                    return json_error(
                        actix_web::http::StatusCode::BAD_REQUEST,
                        "invalid thumbnail URL",
                    );
                }
                continue;
            }
            let query = match path {
                "/nickname" => Some(
                    "UPDATE console_profiles SET nickname = $1, updated_at = now() WHERE pid = $2",
                ),
                "/extras/self/nxAccount" => Some(
                    "UPDATE console_profiles SET nx_account = $1, updated_at = now() WHERE pid = $2",
                ),
                "/extras/self/playLog" | "/extras/everyone/playLog" => Some(
                    "UPDATE console_profiles SET play_log = $1, updated_at = now() WHERE pid = $2",
                ),
                "/extras/self/mii" => {
                    Some("UPDATE console_profiles SET mii = $1, updated_at = now() WHERE pid = $2")
                }
                _ => None,
            };
            if let Some(query) = query
                && sqlx::query(query)
                    .bind(value)
                    .bind(caller.pid)
                    .execute(db)
                    .await
                    .is_err()
            {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "profile update failed",
                );
            }
        }
    }
    match identity(db, caller.pid).await {
        Ok(Some(updated)) => HttpResponse::Ok().json(user_object(&updated, &did)),
        _ => json_error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "profile unavailable",
        ),
    }
}
