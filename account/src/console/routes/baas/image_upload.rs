use crate::console::*;

pub(crate) async fn image_upload(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
    body: &[u8],
) -> HttpResponse {
    let Some(identity) = baas_identity(db, console, request).await else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "token required");
    };
    if body.len() > 4_000_000 {
        return json_error(
            actix_web::http::StatusCode::PAYLOAD_TOO_LARGE,
            "image too large",
        );
    }
    let data = if let Ok(parsed) = serde_json::from_slice::<Value>(body) {
        if let Some(owner_id) = parsed.get("ownerId") {
            let Some(owner_id) = owner_id.as_str() else {
                return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid owner");
            };
            if owner_id != identity.baas_user_id {
                return json_error(actix_web::http::StatusCode::FORBIDDEN, "wrong owner");
            }
        }
        let encoded = [
            "rawContent",
            "image",
            "data",
            "imageData",
            "thumbnail",
            "jpeg",
            "content",
        ]
        .iter()
        .find_map(|key| parsed.get(*key).and_then(Value::as_str));
        match encoded.and_then(|value| base64::engine::general_purpose::STANDARD.decode(value).ok())
        {
            Some(value) => value,
            None => return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid image"),
        }
    } else {
        body.to_vec()
    };
    if data.len() > 2_000_000 || !data.starts_with(&[0xff, 0xd8, 0xff]) {
        return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid JPEG");
    }
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(&data));
    if decoder.read_info().is_err() {
        return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid JPEG");
    }
    let Some(info) = decoder.info() else {
        return json_error(actix_web::http::StatusCode::BAD_REQUEST, "invalid JPEG");
    };
    let id = hex::encode(&Sha256::digest(&data)[..8]);
    let updated_at: DateTime<Utc> = match sqlx::query_scalar("UPDATE console_profiles SET avatar = $1, avatar_id = $2, avatar_updated_at = now(), updated_at = now() WHERE pid = $3 RETURNING avatar_updated_at")
        .bind(data).bind(&id).bind(identity.pid).fetch_one(db).await {
        Ok(value) => value,
        Err(_) => return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,"image upload failed"),
    };
    let timestamp = updated_at.timestamp();
    HttpResponse::Ok().json(json!({
        "id":id,
        "ownerId":identity.baas_user_id,
        "owner":{"id":identity.baas_user_id},
        "state":"STORED",
        "content":{
            "id":id,
            "width":info.width,
            "height":info.height,
            "format":"jpg",
            "url":format!("https://cdn-image-{BAAS_HOST}/1/{id}"),
            "urlExpiresAt":2_147_483_647
        },
        "createdAt":timestamp,
        "updatedAt":timestamp
    }))
}
