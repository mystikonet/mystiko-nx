use crate::desktop::*;

pub(crate) async fn game_stats(state: web::Data<State>) -> HttpResponse {
    let count = sqlx::query_scalar::<_, i64>("WITH active AS (SELECT pid FROM desktop_presence WHERE expires_at>now() AND status>0 AND app_id='010028600ebda000' UNION SELECT s.owner_pid FROM game_sessions s JOIN tenants t ON t.id=s.tenant_id WHERE s.expires_at>now() AND t.application_id='010028600ebda000' UNION SELECT m.pid FROM game_session_members m JOIN game_sessions s ON s.id=m.session_id JOIN tenants t ON t.id=s.tenant_id WHERE s.expires_at>now() AND t.application_id='010028600ebda000') SELECT count(*) FROM active")
        .fetch_one(&state.db).await;
    match count {
        Ok(connected) => HttpResponse::Ok().json(json!({"online":true,"connected":connected})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}