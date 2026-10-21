use crate::desktop::*;

pub(crate) async fn my_lobby(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let session = sqlx::query("SELECT s.id,s.owner_pid,s.capacity,s.tenant_id,t.application_id FROM game_sessions s JOIN tenants t ON t.id=s.tenant_id WHERE s.expires_at>now() AND (s.owner_pid=$1 OR EXISTS(SELECT 1 FROM game_session_members m WHERE m.session_id=s.id AND m.pid=$1)) ORDER BY s.created_at DESC LIMIT 1")
        .bind(account.pid).fetch_optional(&state.db).await;
    let session = match session {
        Ok(Some(value)) => value,
        Ok(None) => return HttpResponse::Ok().json(json!({"in_lobby":false})),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    };
    let id: Uuid = session.get("id");
    let owner: i64 = session.get("owner_pid");
    let title: String = session.get("application_id");
    let rows = sqlx::query("SELECT a.pid,a.username,a.friend_code,a.profile FROM accounts a WHERE a.pid=$1 OR a.pid IN (SELECT pid FROM game_session_members WHERE session_id=$2) ORDER BY a.pid")
        .bind(owner).bind(id).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => {
            let players: Vec<Value> = rows.into_iter().map(|row| {
                let pid: i64 = row.get("pid");
                let profile: Value = row.get("profile");
                let username: String = row.get("username");
                let image = profile.get("image").and_then(Value::as_str).unwrap_or_default();
                json!({"pid":pid,"name":profile.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(&username),"known":true,"friend_code":row.get::<String,_>("friend_code"),"avatar_url":if image.is_empty(){String::new()}else{format!("/api/avatar?pid={pid}")},"host":pid==owner,"is_me":pid==account.pid,"title_id":title})
            }).collect();
            HttpResponse::Ok().json(json!({"in_lobby":true,"title_id":title,"lobby":{"type":"game","state":"","state_code":"matched","id":u64::from_be_bytes(id.as_bytes()[..8].try_into().unwrap()),"count":players.len(),"max":session.get::<i32,_>("capacity")},"players":players}))
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
