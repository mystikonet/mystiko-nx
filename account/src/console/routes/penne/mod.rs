// penne: new notification system (i preferred the old xmpp one...)
pub(crate) mod delivery;
pub(crate) mod fro_stream;
pub(crate) mod frontlines;
pub(crate) mod god;
pub(crate) mod login_tickets;
pub(crate) mod val_dispatch;
pub(crate) mod wire;
fn frontline() -> String {
    std::env::var("MYSTIKO_PENNE_FRONTLINE")
        .unwrap_or_else(|_| "fro-4.hac.lp1.penne.srv.mystiko.ink".into())
}

use crate::console::*;
fn bearer_value(value: &str) -> Option<&str> {
    let (scheme, credential) = value.trim().split_once([' ', '\t'])?;
    let credential = credential.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !credential.is_empty()).then_some(credential)
}

fn device_token(request: &HttpRequest) -> Option<&str> {
    request
        .headers()
        .get("X-DeviceAuthorization")
        .or_else(|| request.headers().get("Authorization"))
        .and_then(|v| v.to_str().ok())
        .and_then(bearer_value)
}

async fn associate(
    db: &PgPool,
    fields: &Value,
    subject: &str,
    provisional: bool,
) -> Result<(sqlx::Transaction<'static, sqlx::Postgres>, String), HttpResponse> {
    let id = fields["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| fields["penne_id"].as_str())
        .unwrap_or_default();
    let digest = fields["password"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(token_hash);
    let unavailable = |_: sqlx::Error| HttpResponse::ServiceUnavailable().finish();
    let mut tx = db.begin().await.map_err(unavailable)?;
    let valid: bool = if !provisional && digest.is_none() {
        sqlx::query_scalar("SELECT true FROM penne_registrations r
             WHERE r.penne_id=$1 AND r.device_subject=$2 AND r.revoked_at IS NULL
             AND (r.password_hash IS NOT NULL OR EXISTS (
                 SELECT FROM penne_links l WHERE l.penne_id=r.penne_id AND l.device_subject=r.device_subject
             )) FOR UPDATE")
            .bind(id).bind(subject).fetch_optional(&mut *tx).await.map_err(unavailable)?.unwrap_or(false)
    } else {
        sqlx::query_scalar("SELECT switch.penne_associate($1,$2,$3,$4)")
            .bind(id)
            .bind(subject)
            .bind(digest)
            .bind(provisional)
            .fetch_one(&mut *tx)
            .await
            .map_err(unavailable)?
    };
    if !valid {
        let reason = sqlx::query_scalar::<_, String>(
            "SELECT CASE WHEN revoked_at IS NOT NULL THEN 'revoked'
                         WHEN device_subject<>$2 THEN 'device_mismatch'
                         WHEN $3 THEN 'password_mismatch'
                         ELSE 'incomplete_registration' END
               FROM penne_registrations WHERE penne_id=$1",
        )
        .bind(id)
        .bind(subject)
        .bind(fields["password"].as_str().is_some_and(|s| !s.is_empty()))
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        eprintln!(
            "penne association rejected provisional={provisional} reason={}",
            reason.as_deref().unwrap_or("unknown_registration")
        );
        return Err(HttpResponse::Unauthorized()
            .json(json!({"status":401,"title":"authentication required"})));
    }
    Ok((tx, id.to_owned()))
}

pub(super) fn log_diagnostics(request: &HttpRequest) {
    let field = |key: &'static str| {
        request
            .headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 24
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
            .unwrap_or("-")
    };
    eprintln!(
        "penne-client http={:?} fro_result={} login_try={} npc={} execution={}",
        request.version(),
        field("X-Fro-Result"),
        field("X-Login-Try"),
        field("X-Npc"),
        field("X-Execution")
    );
}

fn client_device_id(request: &HttpRequest) -> Option<&str> {
    let ua = request.headers().get("User-Agent")?.to_str().ok()?;
    let (_, rest) = ua.split_once("did:")?;
    let id = rest.split([';', ' ', ')']).next()?;
    (!id.eq_ignore_ascii_case("openpak-device") && !id.bytes().all(|b| b == b'0')).then_some(id)
}
