use super::{
    Account, State, error, internal_allowed, issue_session, new_nex_password, password_digest,
    requester, valid_title_id, valid_username,
};
use actix_web::http::StatusCode;
use actix_web::{HttpRequest, HttpResponse, web};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use rand::{TryRng, rngs::SysRng};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

pub(crate) mod api;
pub(crate) mod game_stats;

async fn authenticated(state: &State, request: &HttpRequest) -> Result<Account, HttpResponse> {
    match requester(&state.db, request).await {
        Ok(Some(account)) => Ok(account),
        Ok(None) => Err(error(StatusCode::UNAUTHORIZED, "session required")),
        Err(_) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        )),
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn title_id(value: &str) -> Option<String> {
    let value = value.to_ascii_lowercase();
    valid_title_id(&value).then_some(value)
}

fn decoded(value: &str, maximum: usize) -> Option<Vec<u8>> {
    let bytes = STANDARD.decode(value).ok()?;
    (bytes.len() <= maximum).then_some(bytes)
}

pub(super) fn profile_value(value: Value, username: &str) -> Value {
    json!({
        "name": value.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(username),
        "image": value.get("image").and_then(Value::as_str).unwrap_or_default(),
        "mii": value.get("mii").and_then(Value::as_str).unwrap_or_default()
    })
}

async fn history_rows(state: &State, pid: i64) -> Result<Vec<Value>, HttpResponse> {
    let rows = sqlx::query("SELECT title_id,name,icon,seconds,last_played FROM desktop_history WHERE pid=$1 ORDER BY last_played DESC LIMIT 500")
        .bind(pid).fetch_all(&state.db).await.map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"))?;
    Ok(rows.into_iter().map(|row| json!({"title_id":row.get::<String,_>("title_id"),"name":row.get::<String,_>("name"),"icon":row.get::<String,_>("icon"),"seconds":row.get::<i64,_>("seconds"),"last_played":row.get::<DateTime<Utc>,_>("last_played").to_rfc3339()})).collect())
}

use api::avatar::avatar;
use api::console_profile::{get_console_profile, update_console_profile};
use api::fest_logo::get::fest_logo;
use api::fest_logo::put::set_fest_logo;
use api::friends::decline::decline;
use api::friends::favorite::favorite;
use api::friends::feed::friend_feed;
use api::friends::history::friend_history;
use api::friends::index::list_friends;
use api::friends::remove::remove;
use api::game_icon::game_icon;
use api::game_invitations::get::invitations;
use api::game_invitations::post::change_invitations;
use api::guest::guest;
use api::history::get::history;
use api::history::put::merge_history;
use api::me::me;
use api::my_lobby::my_lobby;
use api::names::names;
use api::online_counts::online_counts;
use api::online_status::online_status;
use api::presence::presence;
use api::profile::get::profile;
use api::profile::put::update_profile;
use api::recent_players::recent_players;
use api::report::report;
use api::report_player::report_player;
use api::username::update_username;
use api::username_available::username_available;
use game_stats::sm3dw::game_stats;

pub(crate) fn configure(cfg: &mut web::ServiceConfig) {
    cfg.route("/v1/friends", web::get().to(list_friends))
        .route("/game-stats/sm3dw", web::get().to(game_stats))
        .service(
            web::scope("/api")
                .route("/friends", web::get().to(list_friends))
                .route("/profile", web::get().to(profile))
                .route("/profile", web::put().to(update_profile))
                .route("/console-profile", web::get().to(get_console_profile))
                .route("/console-profile", web::put().to(update_console_profile))
                .route("/avatar", web::get().to(avatar))
                .route("/username", web::put().to(update_username))
                .route("/username-available", web::get().to(username_available))
                .route("/guest", web::post().to(guest))
                .route("/me", web::get().to(me))
                .route("/online-status", web::get().to(online_status))
                .route("/presence", web::post().to(presence))
                .route("/online-counts", web::get().to(online_counts))
                .route("/names", web::get().to(names))
                .route("/game-stats", web::get().to(game_stats))
                .route("/friends/decline", web::post().to(decline))
                .route("/friends/remove", web::post().to(remove))
                .route("/friends/favorite", web::post().to(favorite))
                .route("/history", web::get().to(history))
                .route("/history", web::put().to(merge_history))
                .route("/friends/history", web::get().to(friend_history))
                .route("/friends/feed", web::get().to(friend_feed))
                .route("/game-invitations", web::get().to(invitations))
                .route("/game-invitations", web::post().to(change_invitations))
                .route("/my-lobby", web::get().to(my_lobby))
                .route("/recent-players", web::get().to(recent_players))
                .route("/report", web::post().to(report))
                .route("/report-player", web::post().to(report_player))
                .route("/fest-logo", web::get().to(fest_logo))
                .route("/fest-logo", web::put().to(set_fest_logo))
                .route("/game-icon/{title_id}", web::get().to(game_icon)),
        );
}
