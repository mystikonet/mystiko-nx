use crate::console::routes::RouteContext;
use crate::console::*;

pub(crate) async fn try_route(ctx: &RouteContext<'_>) -> Option<HttpResponse> {
    let hostname = ctx.hostname;
    let path = ctx.path;
    let method = ctx.method;
    let console = ctx.console;
    let request = ctx.request;
    if matches_host(hostname, "god.hac.lp1.penne.srv.nintendo.net") && path == "/v1/immigrate" {
        return Some(HttpResponse::NotFound().json(json!({})));
    }
    if matches_host(&hostname, "god.hac.lp1.penne.srv.nintendo.net")
        && method == Method::POST
        && path == "/v1/penne_ids"
    {
        eprintln!("penne-god penne_ids request host={hostname}");
        if console.dauth_public_key.is_none() {
            eprintln!("penne-god penne_ids rejected reason=dauth_key_unconfigured");
            return Some(json_error(
                actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                "dauth public key not configured",
            ));
        }
        let Some(subject) = crate::console::routes::penne::device_token(request)
            .and_then(|token| console.verify_dauth_device(token))
            .and_then(|c| c["sub"].as_str().map(str::to_owned))
        else {
            eprintln!("penne-god penne_ids rejected reason=invalid_device_token");
            return Some(json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device token",
            ));
        };
        let input: Value = serde_json::from_slice(ctx.body).unwrap_or_default();
        let old = input["id"]
            .as_str()
            .filter(|v| !v.is_empty())
            .or_else(|| input["penne_id"].as_str())
            .unwrap_or_default();
        let password = input["password"].as_str().unwrap_or_default();
        return Some(match rotate(ctx.db, &subject, old, password).await {
            Ok(Some((id, password))) => {
                HttpResponse::Ok().json(json!({"id":id,"password":password}))
            }
            Ok(None) => HttpResponse::Forbidden().finish(),
            Err(_) => HttpResponse::ServiceUnavailable().finish(),
        });
    }
    None
}

pub(in crate::console::routes::penne) async fn rotate(
    db: &PgPool,
    subject: &str,
    old: &str,
    password: &str,
) -> sqlx::Result<Option<(String, String)>> {
    let mut tx = db.begin().await?;
    if !old.is_empty() && !password.is_empty() {
        let known:Option<(String,Option<Vec<u8>>,bool)>=sqlx::query_as("SELECT device_subject,password_hash,revoked_at IS NULL FROM penne_registrations WHERE penne_id=$1 FOR UPDATE")
            .bind(old).fetch_optional(&mut *tx).await?;
        if let Some((owner, digest, active)) = known {
            if !active
                || owner != subject
                || digest.is_some_and(|v| !bool::from(v.ct_eq(&token_hash(password))))
            {
                return Ok(None);
            }
            sqlx::query("UPDATE penne_registrations SET revoked_at=now() WHERE penne_id=$1")
                .bind(old)
                .execute(&mut *tx)
                .await?;
        }
    }
    let id = format!("p{}", Uuid::new_v4().simple());
    let password = Uuid::new_v4().simple().to_string();
    sqlx::query(
        "INSERT INTO penne_registrations(penne_id,device_subject,password_hash) VALUES($1,$2,$3)",
    )
    .bind(&id)
    .bind(subject)
    .bind(token_hash(&password))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some((id, password)))
}
