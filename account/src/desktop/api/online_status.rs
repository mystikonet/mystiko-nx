use crate::desktop::*;

pub(crate) async fn online_status(state: web::Data<State>, request: HttpRequest) -> HttpResponse {
    let Some(token) = request
        .headers()
        .get("Authorization")
        .and_then(|header| header.to_str().ok())
        .and_then(|header| header.strip_prefix("Bearer "))
    else {
        return error(StatusCode::UNAUTHORIZED, "session required");
    };
    let row = sqlx::query("SELECT a.disabled,b.pid IS NOT NULL AS banned FROM sessions s JOIN accounts a ON a.pid=s.pid LEFT JOIN account_bans b ON b.pid=a.pid WHERE s.token_hash=$1 AND s.revoked_at IS NULL AND s.expires_at>now()")
        .bind(crate::token_hash(token)).fetch_optional(&state.db).await;
    match row {
        Ok(Some(row)) => {
            let blocked = row.get::<bool, _>("disabled") || row.get::<bool, _>("banned");
            HttpResponse::Ok()
                .json(json!({"allow":!blocked,"reason":if blocked {"disabled"} else {""}}))
        }
        Ok(None) => error(StatusCode::UNAUTHORIZED, "invalid session"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
