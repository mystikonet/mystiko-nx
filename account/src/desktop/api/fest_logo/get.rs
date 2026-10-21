use crate::desktop::*;

pub(crate) async fn fest_logo(state: web::Data<State>) -> HttpResponse {
    match sqlx::query_scalar::<_, String>("SELECT logo FROM desktop_fest_logo WHERE id=TRUE")
        .fetch_optional(&state.db)
        .await
    {
        Ok(value) => HttpResponse::Ok().json(json!({"logo":value.unwrap_or_default()})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
