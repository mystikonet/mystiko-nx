use crate::desktop::*;

pub(crate) async fn report(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let comment = text(&body, "comment");
    let log = text(&body, "log");
    if comment.len() > 4096
        || log.len() > 96 * 1024
        || text(&body, "error_code").len() > 64
        || text(&body, "game").len() > 64
        || text(&body, "version").len() > 64
    {
        return error(StatusCode::BAD_REQUEST, "report too large");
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
    match sqlx::query("INSERT INTO desktop_reports (id,reporter_pid,kind,comment,error_code,game,version,log_tail) VALUES ($1,$2,'client',$3,$4,$5,$6,$7)")
        .bind(Uuid::new_v4()).bind(account.pid).bind(comment).bind(text(&body,"error_code")).bind(text(&body,"game"))
        .bind(text(&body,"version")).bind(log).execute(&state.db).await {
        Ok(_) => HttpResponse::Accepted().finish(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR,"database unavailable"),
    }
}
