use crate::desktop::*;

pub(crate) async fn list_friends(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rows = sqlx::query("SELECT a.pid,a.username,a.friend_code,a.mii_name,a.profile,c.na_id,c.avatar,f.created_at AS friends_since,p.updated_at AS last_seen,EXISTS(SELECT 1 FROM console_friend_favorites v WHERE v.owner_pid=$1 AND v.friend_pid=a.pid) AS favorite,CASE WHEN p.expires_at>now() THEN p.status ELSE 0 END AS status,CASE WHEN p.expires_at>now() THEN p.app_id ELSE '' END AS app_id,CASE WHEN p.expires_at>now() THEN p.app_detail ELSE '' END AS app_detail,CASE WHEN p.expires_at>now() THEN p.app_field ELSE ''::bytea END AS app_field,COALESCE(h.name,'') AS game,COALESCE(h.icon,'') AS icon FROM friendships f JOIN accounts a ON a.pid=CASE WHEN f.pid_low=$1 THEN f.pid_high ELSE f.pid_low END LEFT JOIN console_profiles c ON c.pid=a.pid LEFT JOIN desktop_presence p ON p.pid=a.pid LEFT JOIN desktop_history h ON h.pid=a.pid AND h.title_id=p.app_id WHERE (f.pid_low=$1 OR f.pid_high=$1) AND NOT a.disabled ORDER BY a.username")
        .bind(account.pid).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => HttpResponse::Ok().json(rows.into_iter().map(|row| {
            let profile: Value = row.get("profile");
            let pid: i64 = row.get("pid");
            let username: String = row.get("username");
            let console_avatar: Option<Vec<u8>> = row.get("avatar");
            let image = profile.get("image").and_then(Value::as_str).filter(|image| !image.is_empty()).map(str::to_owned).unwrap_or_else(|| console_avatar.as_ref().filter(|bytes| bytes.starts_with(&[0xff,0xd8])).map(|bytes| STANDARD.encode(bytes)).unwrap_or_default());
            json!({"pid":pid,"username":username,"name":profile.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(&username),"mii_name":row.get::<String,_>("mii_name"),"friend_code":row.get::<String,_>("friend_code"),"image":image,"favorite":row.get::<bool,_>("favorite"),"avatar_url":if image.is_empty() { String::new() } else { format!("/api/avatar?pid={pid}") },"nsa":row.get::<Option<String>,_>("na_id").unwrap_or_else(|| format!("{pid:016x}")),"since":row.get::<DateTime<Utc>,_>("friends_since").timestamp(),"last_seen":row.get::<Option<DateTime<Utc>>,_>("last_seen").map(|seen|seen.to_rfc3339()).unwrap_or_default(),"presence":{"status":row.get::<i32,_>("status"),"app_id":row.get::<String,_>("app_id"),"app_detail":row.get::<String,_>("app_detail"),"app_field":STANDARD.encode(row.get::<Vec<u8>,_>("app_field")),"game":row.get::<String,_>("game"),"platform":if row.get::<i32,_>("status")>0 {"Ryujinx"} else {""},"icon":row.get::<String,_>("icon")}})
        }).collect::<Vec<_>>()),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
