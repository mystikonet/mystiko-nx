use crate::desktop::*;

pub(crate) async fn set_fest_logo(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    if !internal_allowed(&request, &state) {
        return error(StatusCode::UNAUTHORIZED, "internal token required");
    }
    let logo = text(&body, "logo");
    if !matches!(
        logo,
        "" | "default" | "lovefest" | "splatoween" | "frosty" | "spring" | "summer" | "grand"
    ) {
        return error(StatusCode::BAD_REQUEST, "invalid fest logo");
    }
    match sqlx::query("INSERT INTO desktop_fest_logo (id,logo) VALUES (TRUE,$1) ON CONFLICT (id) DO UPDATE SET logo=EXCLUDED.logo,updated_at=now()")
        .bind(logo).execute(&state.db).await {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
