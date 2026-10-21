use crate::desktop::*;

pub(crate) async fn decline(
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
    match sqlx::query("DELETE FROM friend_requests WHERE (sender_pid=$1 AND recipient_pid=$2) OR (sender_pid=$2 AND recipient_pid=$1)")
        .bind(pid).bind(account.pid).execute(&state.db).await {
        Ok(result) if result.rows_affected() > 0 => HttpResponse::NoContent().finish(),
        Ok(_) => error(StatusCode::NOT_FOUND, "friend request not found"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
