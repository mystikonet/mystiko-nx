use crate::desktop::*;

pub(crate) async fn history(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    match history_rows(&state, account.pid).await {
        Ok(history) => HttpResponse::Ok().json(json!({"history":history})),
        Err(response) => response,
    }
}
