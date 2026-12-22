use crate::console::*;

pub(crate) async fn baas_login(
    db: &PgPool,
    console: &ConsoleState,
    body: &[u8],
    federation: bool,
) -> HttpResponse {
    let fields = form(body);
    let did = value(&fields, "id");
    if federation {
        let Some(claims) = console.verify(value(&fields, "idToken"), NA_ISSUER) else {
            return json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "account token required",
            );
        };
        let Some(na_id) = claims.get("sub").and_then(Value::as_str) else {
            return json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "account token required",
            );
        };
        let Ok(Some(identity)) = identity_by_na(db, na_id).await else {
            return json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "account not found",
            );
        };
        if let Some(linked) = device_identity(db, did, value(&fields, "password")).await {
            if linked.pid != identity.pid {
                return json_error(
                    actix_web::http::StatusCode::FORBIDDEN,
                    "account does not match device",
                );
            }
            return baas_login_response(console, &identity, did);
        }
        if pending_device_user_id(db, did, value(&fields, "password"))
            .await
            .is_none()
        {
            return json_error(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid device credentials",
            );
        }
        let mut transaction = match db.begin().await {
            Ok(value) => value,
            Err(_) => {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "device link failed",
                );
            }
        };
        let moved = sqlx::query(
            "WITH moved AS (
                DELETE FROM console_pending_devices WHERE id=$1 RETURNING id,password_hash,baas_user_id
            ), linked AS (
                UPDATE penne_links SET baas_user_id=$3 FROM moved
                WHERE penne_links.baas_user_id=moved.baas_user_id
            )
            INSERT INTO console_devices(id,pid,password_hash) SELECT id,$2,password_hash FROM moved",
        )
        .bind(did)
        .bind(identity.pid)
        .bind(&identity.baas_user_id)
        .execute(&mut *transaction)
        .await;
        if !matches!(moved, Ok(ref result) if result.rows_affected() == 1) {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device link failed",
            );
        }
        if transaction.commit().await.is_err() {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "device link failed",
            );
        }
        return baas_login_response(console, &identity, did);
    }
    if let Some(identity) = device_identity(db, did, value(&fields, "password")).await {
        return baas_login_response(console, &identity, did);
    }
    if let Some(baas_user_id) = pending_device_user_id(db, did, value(&fields, "password")).await {
        return pending_login_response(console, &baas_user_id, did);
    }
    let linked: sqlx::Result<bool> =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM console_devices WHERE id = $1)")
            .bind(did)
            .fetch_one(db)
            .await;
    let pending: sqlx::Result<bool> =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM console_pending_devices WHERE id = $1)")
            .bind(did)
            .fetch_one(db)
            .await;
    eprintln!(
        "baas-login rejected linked_device={:?} pending_device={:?}",
        linked.ok(),
        pending.ok()
    );
    json_error(
        actix_web::http::StatusCode::UNAUTHORIZED,
        "invalid device credentials",
    )
}
