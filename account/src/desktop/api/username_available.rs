use crate::desktop::*;

pub(crate) async fn username_available(
    state: web::Data<State>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let username = query
        .get("username")
        .map(String::as_str)
        .unwrap_or_default()
        .trim();
    if !valid_username(username) {
        return HttpResponse::Ok().json(json!({"available": false}));
    }
    match sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS(SELECT 1 FROM accounts WHERE lower(username) = lower($1))",
    )
    .bind(username)
    .fetch_one(&state.db)
    .await
    {
        Ok(available) => HttpResponse::Ok().json(json!({"available": available})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
