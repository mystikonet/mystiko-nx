use crate::desktop::*;

pub(crate) async fn change_invitations(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    match text(&body, "action") {
        "dismiss" => {
            let Ok(id) = Uuid::parse_str(text(&body, "id")) else {
                return error(StatusCode::BAD_REQUEST, "invalid invitation");
            };
            match sqlx::query("DELETE FROM desktop_invitations WHERE id=$1 AND recipient_pid=$2")
                .bind(id)
                .bind(account.pid)
                .execute(&state.db)
                .await
            {
                Ok(_) => HttpResponse::NoContent().finish(),
                Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
            }
        }
        "send" => {
            let Some(title) = title_id(text(&body, "title_id")) else {
                return error(StatusCode::BAD_REQUEST, "invalid title id");
            };
            let Some(recipients) = body
                .get("recipients")
                .and_then(Value::as_array)
                .filter(|items| (1..=15).contains(&items.len()))
            else {
                return error(StatusCode::BAD_REQUEST, "invalid recipients");
            };
            let data = text(&body, "user_data");
            let description = text(&body, "description");
            if decoded(data, 1024).is_none() || decoded(description, 3072).is_none() {
                return error(StatusCode::BAD_REQUEST, "invalid invitation data");
            }
            let mut tx = match state.db.begin().await {
                Ok(value) => value,
                Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
            };
            let mut seen = std::collections::HashSet::new();
            for recipient in recipients {
                let Some(pid) = recipient
                    .as_i64()
                    .filter(|pid| *pid > 0 && *pid != account.pid && seen.insert(*pid))
                else {
                    return error(StatusCode::BAD_REQUEST, "invalid recipient");
                };
                let friend = sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM friendships WHERE pid_low=LEAST($1,$2) AND pid_high=GREATEST($1,$2))")
                    .bind(account.pid).bind(pid).fetch_one(&mut *tx).await;
                if !matches!(friend, Ok(true)) {
                    return error(StatusCode::FORBIDDEN, "friendship required");
                }
                if sqlx::query("INSERT INTO desktop_invitations (id,sender_pid,recipient_pid,title_id,user_data,description,expires_at) VALUES ($1,$2,$3,$4,$5,$6,now()+interval '5 minutes')")
                    .bind(Uuid::new_v4()).bind(account.pid).bind(pid).bind(&title).bind(data).bind(description).execute(&mut *tx).await.is_err() {
                    return error(StatusCode::INTERNAL_SERVER_ERROR,"database unavailable");
                }
            }
            if tx.commit().await.is_err() {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
            }
            HttpResponse::Accepted().json(json!({"sent":seen.len()}))
        }
        _ => error(StatusCode::BAD_REQUEST, "invalid action"),
    }
}
