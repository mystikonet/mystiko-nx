use crate::desktop::*;

pub(crate) async fn update_profile(
    state: web::Data<State>,
    request: HttpRequest,
    body: web::Json<Value>,
) -> HttpResponse {
    let account = match authenticated(&state, &request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = text(&body, "name").trim();
    let image = text(&body, "image");
    let mii = text(&body, "mii");
    if name.chars().count() > 48
        || mii.len() > 8192
        || decoded(image, 256 * 1024)
            .is_none_or(|bytes| !bytes.is_empty() && !bytes.starts_with(&[0xff, 0xd8]))
    {
        return error(StatusCode::BAD_REQUEST, "invalid profile");
    }
    let value = json!({"name": if name.is_empty() { &account.username } else { name }, "image": image, "mii": mii});
    match sqlx::query("UPDATE accounts SET profile = $1, mii_name = $2 WHERE pid = $3")
        .bind(&value)
        .bind(if name.is_empty() {
            &account.username
        } else {
            name
        })
        .bind(account.pid)
        .execute(&state.db)
        .await
    {
        Ok(_) => HttpResponse::Ok().json(json!({"profile": value})),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable"),
    }
}
