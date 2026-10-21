use crate::desktop::*;

pub(crate) async fn invitations(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rows = sqlx::query("SELECT i.id,i.sender_pid,a.username AS sender_name,i.title_id,i.user_data,i.expires_at FROM desktop_invitations i JOIN accounts a ON a.pid=i.sender_pid WHERE i.recipient_pid=$1 AND i.expires_at>now() ORDER BY i.created_at DESC")
        .bind(account.pid).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => HttpResponse::Ok().json(json!({"invitations":rows.into_iter().map(|row| json!({"id":row.get::<Uuid,_>("id").to_string(),"sender_pid":row.get::<i64,_>("sender_pid"),"sender_name":row.get::<String,_>("sender_name"),"title_id":row.get::<String,_>("title_id"),"user_data":row.get::<String,_>("user_data"),"expires_at":row.get::<DateTime<Utc>,_>("expires_at").timestamp()})).collect::<Vec<_>>()})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
