use crate::desktop::*;

pub(crate) async fn remove(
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
    let mut tx = match state.db.begin().await {
        Ok(value) => value,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    let removed = sqlx::query(
        "DELETE FROM friendships WHERE pid_low=LEAST($1,$2) AND pid_high=GREATEST($1,$2)",
    )
    .bind(pid)
    .bind(account.pid)
    .execute(&mut *tx)
    .await;
    match removed {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return error(StatusCode::NOT_FOUND, "friendship not found"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
    if sqlx::query("DELETE FROM console_friend_favorites WHERE (owner_pid=$1 AND friend_pid=$2) OR (owner_pid=$2 AND friend_pid=$1)")
        .bind(account.pid).bind(pid).execute(&mut *tx).await.is_err() || tx.commit().await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    }
    HttpResponse::NoContent().finish()
}
