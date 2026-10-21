use crate::desktop::*;

pub(crate) async fn names(
    state: web::Data<State>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let pids = query.get("pids").map(String::as_str).unwrap_or_default();
    let parsed: Vec<i64> = pids
        .split(',')
        .take(51)
        .filter_map(|part| part.parse::<i64>().ok().filter(|pid| *pid > 0))
        .collect();
    if parsed.is_empty() || parsed.len() > 50 {
        return error(StatusCode::BAD_REQUEST, "invalid pids");
    }
    let rows =
        sqlx::query("SELECT pid,username,profile FROM accounts WHERE pid=ANY($1) AND NOT disabled")
            .bind(&parsed)
            .fetch_all(&state.db)
            .await;
    match rows {
        Ok(rows) => {
            let mut names = serde_json::Map::new();
            for row in rows {
                let pid: i64 = row.get("pid");
                let username: String = row.get("username");
                let profile: Value = row.get("profile");
                names.insert(pid.to_string(),json!({"name":profile.get("name").and_then(Value::as_str).filter(|name|!name.is_empty()).unwrap_or(&username)}));
            }
            HttpResponse::Ok().json(json!({"names":names}))
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
