use crate::desktop::*;

pub(crate) async fn profile(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    match sqlx::query_scalar::<_, Value>("SELECT profile FROM accounts WHERE pid = $1")
        .bind(account.pid)
        .fetch_one(&state.db)
        .await
    {
        Ok(value) => {
            HttpResponse::Ok().json(json!({"profile": profile_value(value, &account.username)}))
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
