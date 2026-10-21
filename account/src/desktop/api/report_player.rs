use crate::desktop::*;

pub(crate) async fn report_player(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Some(target) = body
        .get("target_pid")
        .and_then(Value::as_i64)
        .filter(|pid| *pid > 0 && *pid != account.pid)
    else {
        return error(StatusCode::BAD_REQUEST, "invalid target");
    };
    let reason = text(&body, "reason");
    let comment = text(&body, "comment");
    if reason.is_empty() || reason.len() > 64 || comment.len() > 3000 {
        return error(StatusCode::BAD_REQUEST, "invalid report");
    }
    let encountered = sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM game_sessions s WHERE s.created_at>now()-interval '30 days' AND (s.owner_pid=$1 OR EXISTS(SELECT 1 FROM game_session_members m WHERE m.session_id=s.id AND m.pid=$1)) AND (s.owner_pid=$2 OR EXISTS(SELECT 1 FROM game_session_members m WHERE m.session_id=s.id AND m.pid=$2)))")
        .bind(account.pid).bind(target).fetch_one(&state.db).await;
    match encountered {
        Ok(false) => return error(StatusCode::FORBIDDEN, "player not encountered"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
        Ok(true) => {}
    }
    let recent = sqlx::query_scalar::<_,i64>("SELECT count(*) FROM desktop_reports WHERE reporter_pid=$1 AND created_at>now()-interval '1 hour'")
        .bind(account.pid).fetch_one(&state.db).await;
    match recent {
        Ok(count) if count >= 10 => {
            return error(StatusCode::TOO_MANY_REQUESTS, "report limit reached");
        }
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
        _ => {}
    }
    match sqlx::query("INSERT INTO desktop_reports (id,reporter_pid,target_pid,kind,reason,comment) VALUES ($1,$2,$3,'player',$4,$5)")
        .bind(Uuid::new_v4()).bind(account.pid).bind(target).bind(reason).bind(comment).execute(&state.db).await {
        Ok(_) => HttpResponse::Accepted().finish(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR,"database unavailable"),
    }
}
