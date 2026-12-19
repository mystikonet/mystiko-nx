use crate::desktop::*;

pub(crate) async fn update_username(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let username = text(&body, "username").trim();
    if !valid_username(username) {
        return error(StatusCode::BAD_REQUEST, "invalid username");
    }
    match sqlx::query(
        "UPDATE identity.accounts SET username = $1, updated_at = now() WHERE pid = $2",
    )
    .bind(username)
    .bind(account.pid)
    .execute(&state.db)
    .await
    {
        Ok(_) => HttpResponse::Ok().json(json!({"username": username})),
        Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            error(StatusCode::CONFLICT, "username already exists")
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
