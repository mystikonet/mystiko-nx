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
    let valid: bool = sqlx::query_scalar("SELECT switch.penne_associate($1,$2,$3,$4)")
        .bind(id)
        .bind(subject)
        .bind(digest)
        .bind(provisional)
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
    if !valid {
        return Err(HttpResponse::Unauthorized()
            .json(json!({"status":401,"title":"authentication required"})));
    }
    Ok((tx, id.to_owned()))
}
