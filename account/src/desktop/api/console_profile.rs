use crate::desktop::*;
use sha2::{Digest, Sha256};

async fn ensure_profile(state: &State, pid: i64) -> Result<(), HttpResponse> {
    match crate::console::identity(&state.db, pid).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(error(StatusCode::NOT_FOUND, "account not found")),
        Err(_) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database unavailable",
        )),
    }
}

pub(crate) async fn get_console_profile(
    state: web::Data<State>,
    request: HttpRequest,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_profile(&state, account.pid).await {
        return response;
    }
    let row = sqlx::query(
        "SELECT nickname, mii, play_log, nx_account, avatar FROM console_profiles WHERE pid = $1",
    )
    .bind(account.pid)
    .fetch_one(&state.db)
    .await;
    match row {
        Ok(row) => HttpResponse::Ok().json(json!({
            "nickname":row.get::<String,_>("nickname"),
            "mii":row.get::<String,_>("mii"),
            "play_log":row.get::<String,_>("play_log"),
            "nx_account":row.get::<String,_>("nx_account"),
            "avatar":row.get::<Option<Vec<u8>>,_>("avatar").map(|data| STANDARD.encode(data)).unwrap_or_default()
        })),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}

pub(crate) async fn update_console_profile(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_profile(&state, account.pid).await {
        return response;
    }
    let fields = ["nickname", "mii", "play_log", "nx_account"];
    if fields
        .iter()
        .any(|field| !body.get(*field).is_some_and(Value::is_string))
    {
        return error(StatusCode::BAD_REQUEST, "profile fields required");
    }
    let nickname = text(&body, "nickname").trim();
    let mii = text(&body, "mii");
    let play_log = text(&body, "play_log");
    let nx_account = text(&body, "nx_account");
    if nickname.chars().count() > 32
        || nickname.chars().any(char::is_control)
        || mii.len() > 65_536
        || play_log.len() > 65_536
        || nx_account.len() > 65_536
    {
        return error(StatusCode::BAD_REQUEST, "invalid console profile");
    }
    let avatar = match body.get("avatar") {
        None => None,
        Some(Value::String(encoded)) => {
            let Some(data) = decoded(encoded, 2_000_000) else {
                return error(StatusCode::BAD_REQUEST, "invalid avatar");
            };
            if !data.is_empty() && !data.starts_with(&[0xff, 0xd8, 0xff]) {
                return error(StatusCode::BAD_REQUEST, "avatar must be a JPEG");
            }
            if !data.is_empty() {
                let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(&data));
                if decoder.read_info().is_err() || decoder.info().is_none() {
                    return error(StatusCode::BAD_REQUEST, "invalid JPEG");
                }
            }
            Some(data)
        }
        Some(_) => return error(StatusCode::BAD_REQUEST, "invalid avatar"),
    };
    let avatar_id = avatar
        .as_ref()
        .and_then(|data| (!data.is_empty()).then(|| hex::encode(&Sha256::digest(data)[..8])));
    let avatar_bytes = avatar
        .as_ref()
        .and_then(|data| (!data.is_empty()).then_some(data.as_slice()));
    let result = sqlx::query("UPDATE console_profiles SET nickname = $1, mii = $2, play_log = $3, nx_account = $4, avatar = CASE WHEN $5 THEN $6 ELSE avatar END, avatar_id = CASE WHEN $5 THEN $7 ELSE avatar_id END, avatar_updated_at = CASE WHEN $5 THEN now() ELSE avatar_updated_at END, updated_at = now() WHERE pid = $8")
        .bind(nickname)
        .bind(mii)
        .bind(play_log)
        .bind(nx_account)
        .bind(avatar.is_some())
        .bind(avatar_bytes)
        .bind(avatar_id)
        .bind(account.pid)
        .execute(&state.db)
        .await;
    match result {
        Ok(_) => get_console_profile(state, request).await,
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}