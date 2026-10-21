use crate::desktop::*;

pub(crate) async fn friend_history(
    state: web::Data<State>,
    request: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Some(pid) = query.get("pid").and_then(|value| value.parse::<i64>().ok()) else {
        return error(StatusCode::BAD_REQUEST, "invalid pid");
    };
    let friend = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low=LEAST($1,$2) AND pid_high=GREATEST($1,$2))")
        .bind(account.pid).bind(pid).fetch_one(&state.db).await;
    match friend {
        Ok(true) => match history_rows(&state, pid).await {
            Ok(history) => HttpResponse::Ok().json(json!({"history":history})),
            Err(response) => response,
        },
        Ok(false) => error(StatusCode::FORBIDDEN, "friendship required"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
