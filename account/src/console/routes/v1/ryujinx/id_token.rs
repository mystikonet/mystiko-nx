use crate::console::*;

#[post("/v1/ryujinx/id-token")]
pub(crate) async fn issue_ryujinx_id_token(
    state: web::Data<State>,
    console: web::Data<ConsoleState>,
    request: HttpRequest,
    body: web::Json<RyujinxTokenRequest>,
) -> HttpResponse {
    let Some(session) = bearer(&request) else {
        return json_error(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "session required",
        );
    };
    let account = match requester(&state.db, &request).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid session");
        }
        Err(_) => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable",
            );
        }
    };
    if body.program_id.len() != 16 || !body.program_id.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid program id",
        );
    }
    let Ok(program_id) = u64::from_str_radix(&body.program_id, 16) else {
        return json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid program id",
        );
    };
    let title_version = body.title_version.as_deref().unwrap_or_default();
    if title_version.len() > 64
        || !title_version
            .bytes()
            .all(|byte| (0x20..=0x7e).contains(&byte))
    {
        return json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "invalid title version",
        );
    }
    let id_token = ryujinx_token(&console, session, program_id, title_version);
    eprintln!(
        "Ryujinx ID token issued for pid={} program_id={program_id:016X}",
        account.pid
    );
    HttpResponse::Ok().json(json!({
        "id_token":id_token,
        "expires_in":10800
    }))
}