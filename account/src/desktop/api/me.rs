use crate::desktop::*;

pub(crate) async fn me(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let profile = sqlx::query_scalar::<_, Value>("SELECT profile FROM accounts WHERE pid = $1")
        .bind(account.pid)
        .fetch_one(&state.db)
        .await;
    match profile {
        Ok(profile) => HttpResponse::Ok().json(json!({"account":{"pid":account.pid,"username":account.username,"friend_code":account.friend_code,"profile":profile_value(profile,&account.username),"badges":[]}})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}