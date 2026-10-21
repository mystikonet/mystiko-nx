use crate::desktop::*;

pub(crate) async fn game_icon(state: web::Data<State>, path: web::Path<String>) -> HttpResponse {
    let Some(title) = title_id(path.trim_end_matches(".jpg")) else {
        return error(StatusCode::BAD_REQUEST, "invalid title id");
    };
    let icon = sqlx::query_scalar::<_, String>("SELECT icon FROM desktop_history WHERE title_id=$1 AND icon<>'' ORDER BY last_played DESC LIMIT 1")
        .bind(title).fetch_optional(&state.db).await;
    match icon {
        Ok(Some(icon)) => match decoded(&icon, 1024 * 1024) {
            Some(bytes) if bytes.starts_with(&[0xff, 0xd8]) => {
                HttpResponse::Ok().content_type("image/jpeg").body(bytes)
            }
            _ => error(StatusCode::NOT_FOUND, "game icon not found"),
        },
        Ok(None) => error(StatusCode::NOT_FOUND, "game icon not found"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
