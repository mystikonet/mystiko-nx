use crate::desktop::*;

pub(crate) async fn favorite(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Some(pid) = body
        .get("pid")
        .and_then(Value::as_i64)
        .filter(|pid| *pid > 0 && *pid != account.pid)
    else {
        return error(StatusCode::BAD_REQUEST, "invalid pid");
    };
    let favorite = body
        .get("favorite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low=LEAST($1,$2) AND pid_high=GREATEST($1,$2))")
        .bind(pid).bind(account.pid).fetch_one(&state.db).await;
    match exists {
        Ok(false) => return error(StatusCode::NOT_FOUND, "friendship not found"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
        Ok(true) => {}
    }
    let result = if favorite {
        sqlx::query("INSERT INTO console_friend_favorites (owner_pid,friend_pid) VALUES ($1,$2) ON CONFLICT DO NOTHING")
            .bind(account.pid).bind(pid).execute(&state.db).await
    } else {
        sqlx::query("DELETE FROM console_friend_favorites WHERE owner_pid=$1 AND friend_pid=$2")
            .bind(account.pid)
            .bind(pid)
            .execute(&state.db)
            .await
    };
    match result {
        Ok(_) => HttpResponse::Ok().json(json!({"favorite":favorite})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
