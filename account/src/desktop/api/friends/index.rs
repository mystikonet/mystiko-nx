use crate::desktop::*;

pub(crate) async fn list_friends(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rows = sqlx::query("SELECT a.pid,a.username,a.friend_code,a.mii_name,a.profile,c.na_id,c.avatar,f.created_at AS friends_since,p.updated_at AS last_seen,p.expires_at AS desktop_expires_at,EXISTS(SELECT 1 FROM console_friend_favorites v WHERE v.owner_pid=$1 AND v.friend_pid=a.pid) AS favorite,CASE WHEN p.expires_at>now() THEN p.status ELSE 0 END AS status,CASE WHEN p.expires_at>now() THEN p.app_id ELSE '' END AS app_id,CASE WHEN p.expires_at>now() THEN p.app_detail ELSE '' END AS app_detail,CASE WHEN p.expires_at>now() THEN p.app_field ELSE ''::bytea END AS app_field,cp.state AS console_state,cp.extras AS console_extras,cp.updated_at AS console_updated_at,COALESCE(h.name,'') AS game,COALESCE(h.icon,'') AS icon FROM friendships f JOIN accounts a ON a.pid=CASE WHEN f.pid_low=$1 THEN f.pid_high ELSE f.pid_low END LEFT JOIN console_profiles c ON c.pid=a.pid LEFT JOIN desktop_presence p ON p.pid=a.pid LEFT JOIN console_presence cp ON cp.baas_user_id=c.baas_user_id AND cp.expires_at>now() LEFT JOIN desktop_history h ON h.pid=a.pid AND h.title_id=COALESCE(cp.extras #>> '{friends,appInfo:appId}',p.app_id) WHERE (f.pid_low=$1 OR f.pid_high=$1) AND NOT a.disabled ORDER BY a.username")
        .bind(account.pid).fetch_all(&state.db).await;
    match rows {
        Ok(rows) => {
            eprintln!(
                "desktop-friends list pid={} rows={}",
                account.pid,
                rows.len()
            );
            HttpResponse::Ok().json(rows.into_iter().map(|row| {
            let profile: Value = row.get("profile");
            let pid: i64 = row.get("pid");
            let username: String = row.get("username");
            let console_avatar: Option<Vec<u8>> = row.get("avatar");
            let image = profile.get("image").and_then(Value::as_str).filter(|image| !image.is_empty()).map(str::to_owned).unwrap_or_else(|| console_avatar.as_ref().filter(|bytes| bytes.starts_with(&[0xff,0xd8])).map(|bytes| STANDARD.encode(bytes)).unwrap_or_default());
            let desktop_seen: Option<DateTime<Utc>> = row.get("last_seen");
            let console_seen: Option<DateTime<Utc>> = row.get("console_updated_at");
            let desktop_expires_at: Option<DateTime<Utc>> = row.get("desktop_expires_at");
            let desktop_status: i32 = row.get("status");
            let console_state: Option<String> = row.get("console_state");
            let console_extras: Option<Value> = row.get("console_extras");
            let use_console = console_seen.is_some_and(|seen| {
                let console_online = matches!(console_state.as_deref(), Some("ONLINE" | "PLAYING"));
                if console_online != (desktop_status > 0) {
                    console_online
                } else {
                    desktop_expires_at.is_none_or(|expiry| expiry <= Utc::now())
                        || desktop_seen.is_none_or(|desktop| seen >= desktop)
                }
            });
            let (status, app_id, app_detail, app_field, platform, last_seen) = if use_console {
                let extras = console_extras.unwrap_or_default();
                let friends = extras.get("friends");
                let app_id = friends.and_then(|value| value.get("appInfo:appId")).and_then(Value::as_str).unwrap_or_default().to_owned();
                let app_field = friends.and_then(|value| value.get("appField")).and_then(Value::as_str).map(crate::console::app_field_from_json).unwrap_or_default();
                let app_detail = friends.and_then(|value| value.get("appField")).and_then(Value::as_str).and_then(|value| serde_json::from_str::<Value>(value).ok()).and_then(|value| value.get("sys_description").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
                let status = match console_state.as_deref() {
                    Some("ONLINE" | "PLAYING") if !app_id.is_empty() => 2,
                    Some("ONLINE" | "PLAYING") => 1,
                    _ => 0,
                };
                (status, app_id, app_detail, app_field, if status > 0 { "Switch" } else { "" }, console_seen)
            } else {
                (desktop_status, row.get::<String,_>("app_id"), row.get::<String,_>("app_detail"), row.get::<Vec<u8>,_>("app_field"), if desktop_status > 0 { "Ryujinx" } else { "" }, desktop_seen)
            };
            eprintln!("desktop-friends presence resolved caller_pid={} friend_pid={} source={} status={} app_id={} updated_at={:?}", account.pid, pid, if use_console { "penne" } else { "desktop" }, status, app_id, last_seen.map(|value| value.timestamp()));
            json!({"pid":pid,"username":username,"name":profile.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(&username),"mii_name":row.get::<String,_>("mii_name"),"friend_code":row.get::<String,_>("friend_code"),"image":image,"favorite":row.get::<bool,_>("favorite"),"avatar_url":if image.is_empty() { String::new() } else { format!("/api/avatar?pid={pid}") },"nsa":row.get::<Option<String>,_>("na_id").unwrap_or_else(|| format!("{pid:016x}")),"since":row.get::<DateTime<Utc>,_>("friends_since").timestamp(),"last_seen":last_seen.map(|seen|seen.to_rfc3339()).unwrap_or_default(),"presence":{"status":status,"app_id":app_id,"app_detail":app_detail,"app_field":STANDARD.encode(app_field),"game":row.get::<String,_>("game"),"platform":platform,"icon":row.get::<String,_>("icon")}})
        }).collect::<Vec<_>>())
        }
        Err(err) => {
            eprintln!("desktop-friends list failed pid={}: {err}", account.pid);
            error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable")
        }
    }
}
