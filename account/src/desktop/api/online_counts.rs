use crate::desktop::*;

pub(crate) async fn online_counts(state: web::Data<State>) -> HttpResponse {
    match sqlx::query("WITH active AS (SELECT pid,app_id FROM npln_playing UNION SELECT pid,app_id FROM desktop_presence WHERE expires_at>now() AND status>0 AND app_id<>'' UNION SELECT s.owner_pid,t.application_id FROM game_sessions s JOIN tenants t ON t.id=s.tenant_id WHERE s.expires_at>now() UNION SELECT m.pid,t.application_id FROM game_session_members m JOIN game_sessions s ON s.id=m.session_id JOIN tenants t ON t.id=s.tenant_id WHERE s.expires_at>now()) SELECT app_id,count(DISTINCT pid)::int AS players FROM active GROUP BY app_id")
        .fetch_all(&state.db).await {
        Ok(rows) => {
            let mut counts = serde_json::Map::new();
            for row in rows { counts.insert(row.get::<String,_>("app_id"), json!(row.get::<i32,_>("players"))); }
            HttpResponse::Ok().json(json!({"counts":counts}))
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
