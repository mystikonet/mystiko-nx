use crate::console::*;

// todo: debug this, it isnt working
pub(crate) async fn image_download(db: &PgPool, path: &str) -> HttpResponse {
    let id = path.rsplit('/').next().unwrap_or_default();
    if id == "default" {
        return HttpResponse::Ok()
            .content_type("image/jpeg")
            .body(include_bytes!("../../../../assets/default_avatar.jpg").as_slice());
    }
    let avatar: Option<(Vec<u8>,)> = match sqlx::query_as(
        "SELECT avatar FROM console_profiles WHERE avatar_id = $1 AND avatar IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    {
        Ok(value) => value,
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "image unavailable",
            );
        }
    };
    match avatar {
        Some((bytes,)) => HttpResponse::Ok().content_type("image/jpeg").body(bytes),
        None => HttpResponse::NotFound().finish(),
    }
}
