use crate::console::*;

pub(crate) async fn na_profile(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
) -> HttpResponse {
    let Some(claims) = bearer(request).and_then(|token| console.verify(token, NA_ISSUER)) else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "token required");
    };
    let Some(na_id) = claims.get("sub").and_then(Value::as_str) else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid token");
    };
    let identity = match identity_by_na(db, na_id).await {
        Ok(Some(value)) => value,
        _ => return json_error(actix_web::http::StatusCode::NOT_FOUND, "account not found"),
    };
    let nickname = if identity.nickname.is_empty() {
        &identity.username
    } else {
        &identity.nickname
    };
    let timestamps: sqlx::Result<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT a.created_at, p.updated_at FROM accounts a JOIN console_profiles p ON p.pid = a.pid WHERE a.pid = $1",
    )
    .bind(identity.pid)
    .fetch_one(db)
    .await;
    let Ok((created_at, updated_at)) = timestamps else {
        return json_error(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "profile unavailable",
        );
    };
    let created_at = created_at.timestamp();
    let updated_at = updated_at.timestamp();
    let screen_name = identity
        .email
        .split_once('@')
        .map(|(local, domain)| {
            format!(
                // using the • character because thats what nintendo returned in its dumps (yes, i checked the unicode)
                "{}•••@{}••••",
                local.chars().next().unwrap_or('u'),
                domain.chars().next().unwrap_or('e')
            )
        })
        .unwrap_or_else(|| "user".to_owned());
    let country = "US";
    // todo: could probably add more of these fields to the db instead of hardcoding
    HttpResponse::Ok().json(json!({
        "id":identity.na_id,
        "nickname":nickname,
        "email":identity.email,
        "emailVerified":true,
        "country":country,
        "language":"en-US",
        "birthday":"2000-01-01",
        "gender":"unknown",
        "region":null,
        "isChild":false,
        "emailOptedInUpdatedAt":created_at,
        "analyticsOptedIn":false,
        "termsAgreementRequired":false,
        "iconUri":"",
        "clientFriendsOptedInUpdatedAt":created_at,
        "analyticsPermissions":{
            "targetMarketing":{"userConfirmed":true,"editable":{"self":true,"admin":false},"updatedAt":updated_at,"permitted":false},
            "dataCollection":{"userConfirmed":true,"editable":{"self":true,"admin":false},"updatedAt":updated_at,"permitted":false},
            "internalAnalysis":{"userConfirmed":true,"editable":{"self":true,"admin":false},"updatedAt":updated_at,"permitted":false}
        },
        "phoneNumberEnabled":false,
        "emailOptedIn":false,
        "agreedTerms":{
            "EULA":{"version":2,"country":country,"agreedAt":created_at},
            "privacyPolicy":{"version":2,"country":country,"agreedAt":created_at}
        },
        "analyticsOptedInUpdatedAt":created_at,
        "clientFriendsOptedIn":true,
        "createdAt":created_at,
        "screenName":screen_name,
        "eachEmailOptedIn":{
            "deals":{"optedIn":false,"updatedAt":created_at},
            "survey":{"optedIn":false,"updatedAt":created_at}
        },
        "loginId":null,
        "updatedAt":updated_at,
        "links":{},
        "timezone":{"utcOffset":"+00:00","name":"UTC","utcOffsetSeconds":0,"id":"UTC"}
    }))
}
