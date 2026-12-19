use crate::console::*;

pub(crate) async fn authorize(
    db: &PgPool,
    console: &ConsoleState,
    request: &HttpRequest,
    body: &[u8],
) -> HttpResponse {
    let fields = if request.method() == Method::POST {
        form(body)
    } else {
        request
            .query_string()
            .split('&')
            .filter_map(|part| part.split_once('='))
            .map(|(key, val)| {
                (
                    key.to_owned(),
                    url::form_urlencoded::parse(format!("{key}={val}").as_bytes())
                        .next()
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default(),
                )
            })
            .collect()
    };
    let redirect_uri = value(&fields, "redirect_uri");
    let client_id = value(&fields, "client_id");
    if redirect_uri.is_empty()
        || client_id.is_empty()
        || (!console.redirect_uris.is_empty()
            && !known_na_redirect(client_id, redirect_uri)
            && !console
                .redirect_uris
                .iter()
                .any(|allowed| allowed == redirect_uri))
    {
        return json_error(
            actix_web::http::StatusCode::BAD_REQUEST,
            "redirect_uri or client_id not allowed",
        );
    }
    let login = value(&fields, "login");
    let account = if request.method() == Method::POST && !login.is_empty() {
        let password = value(&fields, "password").to_owned();
        let result = sqlx::query_as::<_, Account>("SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE (lower(a.email) = lower($1) OR lower(a.username) = lower($1)) AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)")
            .bind(login).fetch_optional(db).await;
        match result {
            Ok(Some(account)) => {
                let password_hash = account.password_hash.clone();
                let password = crate::password_digest(account.pid, &password);
                match web::block(move || verify(password, &password_hash)).await {
                    Ok(Ok(true)) => Some(account),
                    _ => None,
                }
            }
            _ => None,
        }
    } else {
        let token_identity = if let Some(token) = bearer(request) {
            if let Some(claims) = console.verify(token, NA_ISSUER) {
                if claims.get("typ").and_then(Value::as_str) == Some("token") {
                    match claims.get("sub").and_then(Value::as_str) {
                        Some(subject) => identity_by_na(db, subject).await.ok().flatten(),
                        None => None,
                    }
                } else {
                    None
                }
            } else if let Some(claims) = console.verify(token, &baas_issuer()) {
                if claims.get("typ").and_then(Value::as_str) == Some("token")
                    && claims.get("aud").and_then(Value::as_str) == Some(BAAS_AUDIENCE)
                    && claims.get("bs:grt").and_then(Value::as_i64) == Some(2)
                {
                    match claims.get("sub").and_then(Value::as_str) {
                        Some(subject) => identity_by_baas(db, subject).await.ok().flatten(),
                        None => None,
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let token_identity = if token_identity.is_some() {
            token_identity
        } else if let Some(claims) =
            device_bearer(request).and_then(|token| console.verify_dauth_device(token))
        {
            let subject = claims
                .get("sub")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let user_id: Option<String> = sqlx::query_scalar(
                "SELECT baas_user_id FROM penne_device_accounts WHERE device_subject = $1",
            )
            .bind(subject)
            .fetch_optional(db)
            .await
            .ok()
            .flatten();
            match user_id {
                Some(user_id) => identity_by_baas(db, &user_id).await.ok().flatten(),
                None => None,
            }
        } else {
            None
        };
        let token_account = if let Some(identity) = token_identity {
            sqlx::query_as::<_, Account>("SELECT a.pid, a.username, a.email, a.password_hash, a.nex_password, a.friend_code, a.email_verified, a.disabled, a.account_level, a.mii_name FROM accounts a WHERE a.pid = $1 AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM account_bans b WHERE b.pid = a.pid)")
                .bind(identity.pid).fetch_optional(db).await.ok().flatten()
        } else {
            None
        };
        if token_account.is_some() {
            token_account
        } else {
            match request.cookie("mystiko_na") {
                Some(cookie) => account_by_token(db, cookie.value()).await.ok().flatten(),
                None => None,
            }
        }
    };
    let Some(account) = account else {
        if value(&fields, "prompt") == "none" {
            let fragment = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("error", "login_required")
                .append_pair("state", value(&fields, "state"))
                .finish();
            return HttpResponse::Found()
                .insert_header(("Location", format!("{redirect_uri}#{fragment}")))
                .finish();
        }
        return login_page(
            &fields,
            if request.method() == Method::POST {
                "Invalid credentials"
            } else {
                ""
            },
        );
    };
    let identity = match identity(db, account.pid).await {
        Ok(Some(value)) => value,
        _ => {
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "identity unavailable",
            );
        }
    };
    let code = random_token(32);
    if sqlx::query("INSERT INTO console_oauth_codes (code_hash,pid,client_id,redirect_uri,expires_at) VALUES ($1,$2,$3,$4,$5)")
        .bind(token_hash(&code)).bind(identity.pid).bind(client_id).bind(redirect_uri).bind(Utc::now()+Duration::minutes(5)).execute(db).await.is_err() {
        return json_error(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,"authorization unavailable");
    }
    let now = Utc::now().timestamp();
    let code_hash = Sha256::digest(code.as_bytes());
    let id_token = console.sign(
        &console.na_kid,
        &format!("{NA_ISSUER}/1.0.0/certificates"),
        json!({
            "iss":NA_ISSUER,"aud":client_id,"sub":identity.na_id,"typ":"id_token",
            "iat":now-600,"exp":now+900,"jti":Uuid::new_v4(),
            "nonce":value(&fields,"nonce"),"c_hash":URL_SAFE_NO_PAD.encode(&code_hash[..16])
        }),
    );
    let fragment = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("state", value(&fields, "state"))
        .append_pair("session_state", &random_token(16))
        .append_pair("code", &code)
        .append_pair("id_token", &id_token)
        .finish();
    let mut response = HttpResponse::Found();
    response.insert_header(("Location", format!("{redirect_uri}#{fragment}")));
    if request.method() == Method::POST {
        let session = match issue_session(db, &account).await {
            Ok(value) => value,
            Err(_) => {
                return json_error(
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "session unavailable",
                );
            }
        };
        response.insert_header((
            "Set-Cookie",
            format!(
                "mystiko_na={}; Path=/; HttpOnly; Secure; SameSite=Lax",
                session.token
            ),
        ));
    }
    response.finish()
}
