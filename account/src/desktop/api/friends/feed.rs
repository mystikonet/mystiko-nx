use crate::desktop::*;

pub(crate) async fn friend_feed(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rows = sqlx::query("SELECT h.pid,h.title_id,h.name,h.seconds,h.last_played FROM desktop_history h JOIN friendships f ON (f.pid_low=LEAST($1,h.pid) AND f.pid_high=GREATEST($1,h.pid)) WHERE h.pid<>$1 ORDER BY h.last_played DESC LIMIT 200")
        .bind(account.pid).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => HttpResponse::Ok().json(json!({"events":rows.into_iter().map(|row| json!({"pid":row.get::<i64,_>("pid"),"title_id":row.get::<String,_>("title_id"),"name":row.get::<String,_>("name"),"seconds":row.get::<i64,_>("seconds"),"last_played":row.get::<DateTime<Utc>,_>("last_played").to_rfc3339()})).collect::<Vec<_>>()})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
