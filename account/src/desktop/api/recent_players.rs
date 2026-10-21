use crate::desktop::*;

pub(crate) async fn recent_players(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rows = sqlx::query("WITH my_sessions AS (SELECT s.id,s.owner_pid,s.tenant_id,s.created_at FROM game_sessions s WHERE s.created_at>now()-interval '30 days' AND (s.owner_pid=$1 OR EXISTS(SELECT 1 FROM game_session_members m WHERE m.session_id=s.id AND m.pid=$1))), encountered AS (SELECT p.pid,max(s.created_at) AS seen_at,(array_agg(t.application_id ORDER BY s.created_at DESC))[1] AS title_id FROM my_sessions s JOIN tenants t ON t.id=s.tenant_id CROSS JOIN LATERAL (SELECT s.owner_pid AS pid UNION SELECT m.pid FROM game_session_members m WHERE m.session_id=s.id) p WHERE p.pid<>$1 GROUP BY p.pid ORDER BY seen_at DESC LIMIT 50) SELECT e.pid,e.seen_at,e.title_id,a.username,a.friend_code,a.profile FROM encountered e LEFT JOIN accounts a ON a.pid=e.pid")
        .bind(account.pid).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => HttpResponse::Ok().json(json!({"players":rows.into_iter().map(|row| {
            let pid: i64 = row.get("pid");
            let username: Option<String> = row.get("username");
            let profile: Option<Value> = row.get("profile");
            let image = profile.as_ref().and_then(|p|p.get("image")).and_then(Value::as_str).unwrap_or_default();
            json!({"pid":pid,"name":profile.as_ref().and_then(|p|p.get("name")).and_then(Value::as_str).filter(|name|!name.is_empty()).or(username.as_deref()).unwrap_or("Unknown player"),"known":username.is_some(),"friend_code":row.get::<Option<String>,_>("friend_code").unwrap_or_default(),"avatar_url":if image.is_empty(){String::new()}else{format!("/api/avatar?pid={pid}")},"host":false,"is_me":false,"title_id":row.get::<String,_>("title_id"),"seen_at":row.get::<DateTime<Utc>,_>("seen_at").to_rfc3339()})
        }).collect::<Vec<_>>()})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR,"database unavailable"),
    }
}
