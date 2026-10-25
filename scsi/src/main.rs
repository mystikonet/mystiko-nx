/*
    MystikoNX SCSI: Save data cloud reimplementation
    Copyright (C) 2026 Mystiko Network

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU Affero General Public License as published
    by the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU Affero General Public License for more details.

    You should have received a copy of the GNU Affero General Public License
    along with this program.  If not, see <https://www.gnu.org/licenses/>.
*/
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, http::Method, web};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::Utc;
use futures_util::StreamExt;
use hmac::{Hmac, Mac};
use rsa::{
    RsaPublicKey,
    pkcs1::DecodeRsaPublicKey,
    pkcs1v15::{Signature, VerifyingKey},
    pkcs8::DecodePublicKey,
    signature::Verifier,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::Sha256;
use sqlx::{FromRow, PgPool, postgres::PgPoolOptions};
use std::{collections::HashMap, env, io, path::PathBuf};
use tokio::{fs, io::AsyncWriteExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

struct State {
    db: PgPool,
    public_key: RsaPublicKey,
    jwt_issuer: Option<String>,
    jwt_audience: Option<String>,
    default_key_seed_package: Option<String>,
    url_key: Vec<u8>,
    data_dir: PathBuf,
    download_origin: String,
    upload_origin: String,
}

#[derive(Clone, FromRow)]
struct Archive {
    id: i64,
    nsa_id: String,
    application_id: String,
    status: String,
    datatype: i32,
    data: Value,
    key_seed_package: Option<String>,
    timeout_at: Option<i64>,
}

#[derive(Clone, FromRow)]
struct Component {
    id: i64,
    archive_id: i64,
    component_index: i32,
    datatype: String,
    status: String,
    archive_size: Option<i64>,
    encoded_archive_digest: Option<String>,
    blob_size: Option<i64>,
}

#[derive(Deserialize)]
struct JwtHeader {
    alg: String,
    kid: Option<String>,
}

fn fail(status: actix_web::http::StatusCode, message: &'static str) -> HttpResponse {
    HttpResponse::build(status).json(json!({"error": message}))
}

fn bad_request() -> HttpResponse {
    fail(actix_web::http::StatusCode::BAD_REQUEST, "invalid request")
}

fn unavailable() -> HttpResponse {
    fail(
        actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
        "storage unavailable",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn bearer_subject(request: &HttpRequest, state: &State) -> Result<String, Box<HttpResponse>> {
    let token = request
        .headers()
        .get("Authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| {
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "token required",
            ))
        })?;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(Box::new(fail(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid token",
        )));
    }
    let header: JwtHeader = URL_SAFE_NO_PAD
        .decode(parts[0])
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .ok_or_else(|| {
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid token",
            ))
        })?;
    if header.alg != "RS256" {
        return Err(Box::new(fail(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid token",
        )));
    }
    let signature = URL_SAFE_NO_PAD
        .decode(parts[2])
        .ok()
        .and_then(|bytes| Signature::try_from(bytes.as_slice()).ok())
        .ok_or_else(|| {
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid token",
            ))
        })?;
    let input = format!("{}.{}", parts[0], parts[1]);
    VerifyingKey::<Sha256>::new(state.public_key.clone())
        .verify(input.as_bytes(), &signature)
        .map_err(|_| {
            let kid = header
                .kid
                .as_deref()
                .filter(|value| {
                    value.len() <= 64
                        && value.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
                        })
                })
                .unwrap_or("unknown");
            eprintln!(
                "scsi storage token signature mismatch kid={} path={}; check MYSTIKO_SCSI_PUBLIC_KEY_FILE against the BAAS signing key",
                kid,
                request.path()
            );
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid token",
            ))
        })?;
    let claims: Value = URL_SAFE_NO_PAD
        .decode(parts[1])
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .ok_or_else(|| {
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid token",
            ))
        })?;
    let expiry = claims.get("exp").and_then(Value::as_i64).ok_or_else(|| {
        Box::new(fail(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid token",
        ))
    })?;
    if expiry <= Utc::now().timestamp() {
        return Err(Box::new(fail(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "expired token",
        )));
    }
    if let Some(issuer) = &state.jwt_issuer
        && claims.get("iss").and_then(Value::as_str) != Some(issuer)
    {
        return Err(Box::new(fail(
            actix_web::http::StatusCode::UNAUTHORIZED,
            "invalid issuer",
        )));
    }
    if let Some(audience) = &state.jwt_audience {
        let accepted = match claims.get("aud") {
            Some(Value::String(value)) => value == audience,
            Some(Value::Array(values)) => {
                values.iter().any(|value| value.as_str() == Some(audience))
            }
            _ => false,
        };
        if !accepted {
            return Err(Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid audience",
            )));
        }
    }
    let subject = claims
        .get("sub")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| {
            Box::new(fail(
                actix_web::http::StatusCode::UNAUTHORIZED,
                "invalid subject",
            ))
        })?;
    Ok(subject.to_owned())
}

async fn read_body(payload: &mut web::Payload, limit: usize) -> Result<Vec<u8>, HttpResponse> {
    let mut body = Vec::new();
    while let Some(chunk) = payload.next().await {
        let chunk = chunk.map_err(|_| bad_request())?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(fail(
                actix_web::http::StatusCode::PAYLOAD_TOO_LARGE,
                "request too large",
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn signed_url(state: &State, archive: &Archive, component: &Component, method: &str) -> String {
    let expires = Utc::now().timestamp() + 3600;
    let input = format!("{method}\n{}\n{}\n{expires}", archive.id, component.id);
    let mut mac = Hmac::<Sha256>::new_from_slice(&state.url_key).expect("valid HMAC key");
    mac.update(input.as_bytes());
    let signature = hex::encode(mac.finalize().into_bytes());
    let origin = if method == "GET" {
        &state.download_origin
    } else {
        &state.upload_origin
    };
    format!(
        "{origin}/{}/{}/{}_{}.bin?Expires={expires}&sig={signature}",
        archive.nsa_id, archive.application_id, component.id, component.component_index
    )
}

fn component_json(
    state: &State,
    archive: &Archive,
    component: &Component,
    url_method: Option<&str>,
) -> Value {
    let mut value = json!({
        "id": component.id,
        "index": component.component_index,
        "datatype": component.datatype,
        "status": component.status,
        "archive_size": component.archive_size,
        "encoded_archive_digest": component.encoded_archive_digest
    });
    if let Some(method) = url_method {
        let key = if method == "GET" {
            "get_url"
        } else {
            "put_url"
        };
        value[key] = json!(signed_url(state, archive, component, method));
    }
    value
}

async fn components(db: &PgPool, archive_id: i64) -> sqlx::Result<Vec<Component>> {
    sqlx::query_as::<_, Component>("SELECT id, archive_id, component_index, datatype, status, archive_size, encoded_archive_digest, blob_size FROM scsi_components WHERE archive_id = $1 ORDER BY component_index")
        .bind(archive_id)
        .fetch_all(db)
        .await
}

async fn archive_json(
    state: &State,
    archive: &Archive,
    include_components: bool,
    download: bool,
) -> sqlx::Result<Value> {
    let mut value = archive.data.as_object().cloned().unwrap_or_default();
    value.insert("id".to_owned(), json!(archive.id));
    value.insert("nsa_id".to_owned(), json!(archive.nsa_id));
    value.insert("application_id".to_owned(), json!(archive.application_id));
    value.insert("status".to_owned(), json!(archive.status));
    value.insert("datatype".to_owned(), json!(archive.datatype));
    if let Some(timeout) = archive.timeout_at {
        value.insert("timeout_at_as_unixtime".to_owned(), json!(timeout));
    }
    if include_components {
        let rows = components(&state.db, archive.id).await?;
        value.insert(
            "num_of_partitions".to_owned(),
            json!(rows.iter().filter(|row| row.datatype == "save").count()),
        );
        let files = rows
            .iter()
            .filter(|row| !download || row.status == "fixed")
            .map(|row| {
                let url_method = if download {
                    Some("GET")
                } else if archive.status == "uploading"
                    && (row.status == "hand_over" || row.status == "uploading")
                {
                    Some("PUT")
                } else {
                    None
                };
                component_json(state, archive, row, url_method)
            })
            .collect::<Vec<_>>();
        value.insert("component_files".to_owned(), json!(files));
    } else {
        value.remove("component_files");
    }
    Ok(Value::Object(value))
}

async fn load_archive(db: &PgPool, id: i64) -> sqlx::Result<Option<Archive>> {
    sqlx::query_as::<_, Archive>("SELECT id, nsa_id, application_id, status, datatype, data, key_seed_package, timeout_at FROM scsi_archives WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
}

async fn load_component(db: &PgPool, id: i64) -> sqlx::Result<Option<Component>> {
    sqlx::query_as::<_, Component>("SELECT id, archive_id, component_index, datatype, status, archive_size, encoded_archive_digest, blob_size FROM scsi_components WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
}

fn json_body(body: &[u8]) -> Result<Map<String, Value>, Box<HttpResponse>> {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .ok_or_else(|| Box::new(bad_request()))
}

async fn storage(state: &State, request: &HttpRequest, payload: &mut web::Payload) -> HttpResponse {
    let subject = match bearer_subject(request, state) {
        Ok(subject) => subject,
        Err(response) => return *response,
    };
    let parts: Vec<&str> = request.path().trim_matches('/').split('/').collect();
    if parts.len() < 4
        || (parts[..3] != ["api", "console", "v3"] && parts[..3] != ["api", "nx", "v2"])
    {
        return HttpResponse::NotFound().finish();
    }
    match parts[3] {
        "network_service_accounts" if parts.len() == 6 && parts[5] == "notification_tokens" => {
            if parts[4] != subject || request.method() != Method::POST {
                return HttpResponse::NotFound().finish();
            }
            let body = match read_body(payload, 1024 * 1024).await {
                Ok(body) => body,
                Err(response) => return response,
            };
            let fields = match json_body(&body) {
                Ok(fields) => fields,
                Err(response) => return *response,
            };
            HttpResponse::Ok().json(json!({"notification_token": fields.get("notification_token").and_then(Value::as_str).unwrap_or_default()}))
        }
        "save_data_archives" => archive_route(state, request, payload, &subject, &parts[4..]).await,
        "component_files" => component_route(state, request, payload, &subject, &parts[4..]).await,
        _ => HttpResponse::NotFound().finish(),
    }
}

async fn archive_route(
    state: &State,
    request: &HttpRequest,
    payload: &mut web::Payload,
    subject: &str,
    rest: &[&str],
) -> HttpResponse {
    if rest.is_empty() && request.method() == Method::GET {
        let query: HashMap<String, String> =
            serde_urlencoded::from_str(request.query_string()).unwrap_or_default();
        let application_id = query
            .get("application_id")
            .map(String::as_str)
            .unwrap_or("");
        let datatype = query
            .get("datatype")
            .and_then(|value| value.parse::<i32>().ok());
        let rows = match sqlx::query_as::<_, Archive>("SELECT id, nsa_id, application_id, status, datatype, data, key_seed_package, timeout_at FROM scsi_archives WHERE nsa_id = $1 AND status = 'fixed' AND ($2 = '' OR application_id = $2) AND ($3::integer IS NULL OR datatype = $3) ORDER BY id DESC")
            .bind(subject)
            .bind(application_id)
            .bind(datatype)
            .fetch_all(&state.db)
            .await
        {
            Ok(rows) => rows,
            Err(_) => return unavailable(),
        };
        let mut output = Vec::with_capacity(rows.len());
        for row in &rows {
            match archive_json(state, row, false, false).await {
                Ok(value) => output.push(value),
                Err(_) => return unavailable(),
            }
        }
        return HttpResponse::Ok().json(json!({"save_data_archives": output}));
    }
    if rest == ["start_upload"] && request.method() == Method::POST {
        return start_upload(state, payload, subject, None).await;
    }
    let Some(id) = rest.first().and_then(|value| value.parse::<i64>().ok()) else {
        return HttpResponse::NotFound().finish();
    };
    if rest.len() == 2 && rest[1] == "start_upload" && request.method() == Method::POST {
        return start_upload(state, payload, subject, Some(id)).await;
    }
    if rest.len() == 2 && rest[1] == "generate_key_seed_package" && request.method() == Method::POST
    {
        match load_archive(&state.db, id).await {
            Ok(None) => {
                return match &state.default_key_seed_package {
                    Some(package) => {
                        HttpResponse::Ok().json(json!({"encoded_key_seed_package": package}))
                    }
                    None => fail(
                        actix_web::http::StatusCode::NOT_IMPLEMENTED,
                        "key seed generation is unavailable",
                    ),
                };
            }
            Err(_) => return unavailable(),
            Ok(Some(_)) => {}
        }
    }
    let archive = match load_archive(&state.db, id).await {
        Ok(Some(archive)) if archive.nsa_id == subject => archive,
        Ok(_) => return HttpResponse::NotFound().finish(),
        Err(_) => return unavailable(),
    };
    if rest.len() == 1 && request.method() == Method::GET {
        return match archive_json(state, &archive, true, false).await {
            Ok(value) => HttpResponse::Ok().json(json!({"save_data_archive": value})),
            Err(_) => unavailable(),
        };
    }
    if rest.len() == 3
        && rest[1] == "component_files"
        && rest[2] == "create"
        && request.method() == Method::POST
    {
        if archive.status != "uploading" {
            return fail(actix_web::http::StatusCode::CONFLICT, "archive is fixed");
        }
        let body = match read_body(payload, 1024 * 1024).await {
            Ok(body) => body,
            Err(response) => return response,
        };
        let fields = match json_body(&body) {
            Ok(fields) => fields,
            Err(response) => return *response,
        };
        let Some(index) = fields
            .get("index")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
        else {
            return bad_request();
        };
        let datatype = fields
            .get("datatype")
            .and_then(Value::as_str)
            .unwrap_or("save");
        if index < 0 || !matches!(datatype, "meta" | "save") {
            return bad_request();
        }
        let row = sqlx::query_as::<_, Component>("INSERT INTO scsi_components (archive_id, component_index, datatype, status) VALUES ($1, $2, $3, 'hand_over') RETURNING id, archive_id, component_index, datatype, status, archive_size, encoded_archive_digest, blob_size")
            .bind(id).bind(index).bind(datatype).fetch_one(&state.db).await;
        return match row {
            Ok(row) => HttpResponse::Created().json(
                json!({"component_file": component_json(state, &archive, &row, Some("PUT"))}),
            ),
            Err(_) => fail(
                actix_web::http::StatusCode::CONFLICT,
                "component already exists",
            ),
        };
    }
    if rest.len() != 2 || request.method() != Method::POST {
        return HttpResponse::NotFound().finish();
    }
    match rest[1] {
        "generate_key_seed_package" => {
            if let Some(package) = archive
                .key_seed_package
                .or_else(|| state.default_key_seed_package.clone())
            {
                HttpResponse::Ok().json(json!({"encoded_key_seed_package": package}))
            } else {
                fail(
                    actix_web::http::StatusCode::NOT_IMPLEMENTED,
                    "key seed generation is unavailable",
                )
            }
        }
        "start_download" => match archive_json(state, &archive, true, true).await {
            Ok(value) => HttpResponse::Ok().json(json!({"save_data_archive": value})),
            Err(_) => unavailable(),
        },
        "finish_download" => match archive_json(state, &archive, true, false).await {
            Ok(value) => HttpResponse::Ok().json(json!({"save_data_archive": value})),
            Err(_) => unavailable(),
        },
        "extend_upload_timeout" => {
            let timeout = Utc::now().timestamp() + 600;
            if sqlx::query(
                "UPDATE scsi_archives SET timeout_at = $1 WHERE id = $2 AND status = 'uploading'",
            )
            .bind(timeout)
            .bind(id)
            .execute(&state.db)
            .await
            .is_err()
            {
                return unavailable();
            }
            HttpResponse::Ok().json(json!({"code": "2000"}))
        }
        "finish_upload" => finish_upload(state, &archive).await,
        _ => HttpResponse::NotFound().finish(),
    }
}

async fn start_upload(
    state: &State,
    payload: &mut web::Payload,
    subject: &str,
    previous_id: Option<i64>,
) -> HttpResponse {
    let body = match read_body(payload, 1024 * 1024).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let mut fields = match json_body(&body) {
        Ok(fields) => fields,
        Err(response) => return *response,
    };
    let previous = if let Some(id) = previous_id {
        match load_archive(&state.db, id).await {
            Ok(Some(row)) if row.nsa_id == subject && row.status == "fixed" => Some(row),
            Ok(_) => return HttpResponse::NotFound().finish(),
            Err(_) => return unavailable(),
        }
    } else {
        None
    };
    let application_id = fields
        .get("application_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| previous.as_ref().map(|row| row.application_id.clone()));
    let Some(application_id) = application_id.filter(|value| valid_id(value) && value.len() <= 64)
    else {
        return bad_request();
    };
    let datatype = fields
        .get("datatype")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .or_else(|| previous.as_ref().map(|row| row.datatype))
        .unwrap_or(0);
    fields.insert("application_id".to_owned(), json!(application_id));
    fields.insert(
        "saved_at_as_unixtime".to_owned(),
        fields
            .get("saved_at_as_unixtime")
            .cloned()
            .unwrap_or(json!(Utc::now().timestamp())),
    );
    if let Some(previous) = &previous {
        fields.insert(
            "previous_save_data_archive_id".to_owned(),
            json!(previous.id),
        );
        for name in ["device_id", "device_serial", "series_id"] {
            if !fields.contains_key(name)
                && let Some(value) = previous.data.get(name)
            {
                fields.insert(name.to_owned(), value.clone());
            }
        }
    }
    let timeout = Utc::now().timestamp() + 600;
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(_) => return unavailable(),
    };
    let id: i64 = match sqlx::query_scalar("INSERT INTO scsi_archives (nsa_id, application_id, status, datatype, data, key_seed_package, timeout_at) VALUES ($1, $2, 'uploading', $3, $4, $5, $6) RETURNING id")
        .bind(subject)
        .bind(&application_id)
        .bind(datatype)
        .bind(Value::Object(fields))
        .bind(previous.as_ref().and_then(|row| row.key_seed_package.clone()).or_else(|| state.default_key_seed_package.clone()))
        .bind(timeout)
        .fetch_one(&mut *transaction)
        .await
    {
        Ok(id) => id,
        Err(_) => return unavailable(),
    };
    let old_components = if let Some(previous) = &previous {
        match components(&state.db, previous.id).await {
            Ok(rows) => rows,
            Err(_) => return unavailable(),
        }
    } else {
        Vec::new()
    };
    if old_components.is_empty() {
        if sqlx::query("INSERT INTO scsi_components (archive_id, component_index, datatype, status) VALUES ($1, 0, 'meta', 'hand_over')")
            .bind(id).execute(&mut *transaction).await.is_err() {
            return unavailable();
        }
    } else {
        for old in old_components {
            if sqlx::query("INSERT INTO scsi_components (archive_id, component_index, datatype, status, archive_size, encoded_archive_digest) VALUES ($1, $2, $3, 'hand_over', $4, $5)")
                .bind(id).bind(old.component_index).bind(old.datatype)
                .bind(old.archive_size).bind(old.encoded_archive_digest)
                .execute(&mut *transaction).await.is_err() {
                return unavailable();
            }
        }
    }
    if transaction.commit().await.is_err() {
        return unavailable();
    }
    let archive = match load_archive(&state.db, id).await {
        Ok(Some(archive)) => archive,
        _ => return unavailable(),
    };
    match archive_json(state, &archive, true, false).await {
        Ok(value) => HttpResponse::Created().json(json!({"save_data_archive": value})),
        Err(_) => unavailable(),
    }
}

async fn finish_upload(state: &State, archive: &Archive) -> HttpResponse {
    if archive.status != "uploading" {
        return fail(actix_web::http::StatusCode::CONFLICT, "archive is fixed");
    }
    let rows = match components(&state.db, archive.id).await {
        Ok(rows) => rows,
        Err(_) => return unavailable(),
    };
    if !rows.iter().any(|row| row.status == "fixed") {
        return fail(
            actix_web::http::StatusCode::CONFLICT,
            "no component upload completed",
        );
    }
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(_) => return unavailable(),
    };
    if sqlx::query("DELETE FROM scsi_components WHERE archive_id = $1 AND status <> 'fixed'")
        .bind(archive.id)
        .execute(&mut *transaction)
        .await
        .is_err()
    {
        return unavailable();
    }
    let mut fields = archive.data.as_object().cloned().unwrap_or_default();
    fields.insert(
        "finished_at_as_unixtime".to_owned(),
        json!(Utc::now().timestamp()),
    );
    if sqlx::query(
        "UPDATE scsi_archives SET status = 'fixed', timeout_at = NULL, data = $1 WHERE id = $2",
    )
    .bind(Value::Object(fields))
    .bind(archive.id)
    .execute(&mut *transaction)
    .await
    .is_err()
    {
        return unavailable();
    }
    if transaction.commit().await.is_err() {
        return unavailable();
    }
    let updated = match load_archive(&state.db, archive.id).await {
        Ok(Some(updated)) => updated,
        _ => return unavailable(),
    };
    match archive_json(state, &updated, true, false).await {
        Ok(value) => HttpResponse::Ok().json(json!({"save_data_archive": value})),
        Err(_) => unavailable(),
    }
}

async fn component_route(
    state: &State,
    request: &HttpRequest,
    payload: &mut web::Payload,
    subject: &str,
    rest: &[&str],
) -> HttpResponse {
    if rest.len() != 2 || request.method() != Method::POST {
        return HttpResponse::NotFound().finish();
    }
    let Some(id) = rest[0].parse::<i64>().ok() else {
        return HttpResponse::NotFound().finish();
    };
    let component = match load_component(&state.db, id).await {
        Ok(Some(row)) => row,
        Ok(None) => return HttpResponse::NotFound().finish(),
        Err(_) => return unavailable(),
    };
    let archive = match load_archive(&state.db, component.archive_id).await {
        Ok(Some(row)) if row.nsa_id == subject => row,
        Ok(_) => return HttpResponse::NotFound().finish(),
        Err(_) => return unavailable(),
    };
    match rest[1] {
        "signed_uri" if component.status == "fixed" => HttpResponse::Ok().json(json!({
            "component_file": component_json(state, &archive, &component, Some("GET"))
        })),
        "update" if archive.status == "uploading" => {
            if sqlx::query("UPDATE scsi_components SET status = 'uploading' WHERE id = $1")
                .bind(id)
                .execute(&state.db)
                .await
                .is_err()
            {
                return unavailable();
            }
            let mut updated = component;
            updated.status = "uploading".to_owned();
            updated.archive_size = None;
            updated.encoded_archive_digest = None;
            HttpResponse::Ok().json(json!({
                "component_file": component_json(state, &archive, &updated, Some("PUT"))
            }))
        }
        "finish_upload" if archive.status == "uploading" => {
            if component.blob_size.is_none() {
                return fail(actix_web::http::StatusCode::CONFLICT, "blob not uploaded");
            }
            let body = match read_body(payload, 1024 * 1024).await {
                Ok(body) => body,
                Err(response) => return response,
            };
            let fields = match json_body(&body) {
                Ok(fields) => fields,
                Err(response) => return *response,
            };
            let size = fields.get("archive_size").and_then(Value::as_i64);
            let digest = fields.get("encoded_archive_digest").and_then(Value::as_str);
            if size.is_none() || digest.is_none() {
                return bad_request();
            }
            let row = sqlx::query_as::<_, Component>("UPDATE scsi_components SET status = 'fixed', archive_size = $1, encoded_archive_digest = $2 WHERE id = $3 RETURNING id, archive_id, component_index, datatype, status, archive_size, encoded_archive_digest, blob_size")
                .bind(size).bind(digest).bind(id).fetch_one(&state.db).await;
            match row {
                Ok(row) => HttpResponse::Ok()
                    .json(json!({"component_file": component_json(state, &archive, &row, None)})),
                Err(_) => unavailable(),
            }
        }
        _ => HttpResponse::NotFound().finish(),
    }
}

fn blob_path(state: &State, archive_id: i64, component_id: i64) -> PathBuf {
    state
        .data_dir
        .join(archive_id.to_string())
        .join(format!("{component_id}.bin"))
}

fn valid_blob_signature(
    state: &State,
    request: &HttpRequest,
    archive_id: i64,
    component_id: i64,
) -> bool {
    let query: HashMap<String, String> =
        serde_urlencoded::from_str(request.query_string()).unwrap_or_default();
    let Some(expires) = query
        .get("Expires")
        .and_then(|value| value.parse::<i64>().ok())
    else {
        return false;
    };
    if expires < Utc::now().timestamp() || expires > Utc::now().timestamp() + 3600 {
        return false;
    }
    let Some(signature) = query.get("sig").and_then(|value| hex::decode(value).ok()) else {
        return false;
    };
    let method = request.method().as_str();
    let input = format!("{method}\n{archive_id}\n{component_id}\n{expires}");
    let mut mac = Hmac::<Sha256>::new_from_slice(&state.url_key).expect("valid HMAC key");
    mac.update(input.as_bytes());
    mac.verify_slice(&signature).is_ok()
}

async fn blob(
    state: &State,
    request: &HttpRequest,
    payload: &mut web::Payload,
    expected_method: Method,
) -> HttpResponse {
    if request.method() != expected_method {
        return HttpResponse::MethodNotAllowed().finish();
    }
    let path: Vec<&str> = request.path().trim_matches('/').split('/').collect();
    if path.len() != 3 || !valid_id(path[0]) || !valid_id(path[1]) {
        return HttpResponse::NotFound().finish();
    }
    let Some((id_part, index_part)) = path[2]
        .strip_suffix(".bin")
        .and_then(|name| name.split_once('_'))
    else {
        return HttpResponse::NotFound().finish();
    };
    let (Some(id), Some(index)) = (id_part.parse::<i64>().ok(), index_part.parse::<i32>().ok())
    else {
        return HttpResponse::NotFound().finish();
    };
    let component = match load_component(&state.db, id).await {
        Ok(Some(component)) if component.component_index == index => component,
        Ok(_) => return HttpResponse::NotFound().finish(),
        Err(_) => return unavailable(),
    };
    let archive = match load_archive(&state.db, component.archive_id).await {
        Ok(Some(archive)) if archive.nsa_id == path[0] && archive.application_id == path[1] => {
            archive
        }
        Ok(_) => return HttpResponse::NotFound().finish(),
        Err(_) => return unavailable(),
    };
    if !valid_blob_signature(state, request, archive.id, id) {
        return fail(actix_web::http::StatusCode::FORBIDDEN, "invalid signed URL");
    }
    let file_path = blob_path(state, archive.id, id);
    if expected_method == Method::GET {
        if component.status != "fixed" {
            return HttpResponse::NotFound().finish();
        }
        return match fs::File::open(file_path).await {
            Ok(file) => HttpResponse::Ok()
                .content_type("application/octet-stream")
                .streaming(ReaderStream::new(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                HttpResponse::NotFound().finish()
            }
            Err(_) => unavailable(),
        };
    }
    if archive.status != "uploading" || component.status == "fixed" {
        return fail(actix_web::http::StatusCode::CONFLICT, "upload is closed");
    }
    let Some(parent) = file_path.parent() else {
        return unavailable();
    };
    if fs::create_dir_all(parent).await.is_err() {
        return unavailable();
    }
    let temporary = parent.join(format!("{}.tmp", Uuid::new_v4()));
    let mut file = match fs::File::create(&temporary).await {
        Ok(file) => file,
        Err(_) => return unavailable(),
    };
    let mut size = 0usize;
    while let Some(chunk) = payload.next().await {
        let Ok(chunk) = chunk else {
            let _ = fs::remove_file(&temporary).await;
            return bad_request();
        };
        size = size.saturating_add(chunk.len());
        if size > 256 * 1024 * 1024 {
            let _ = fs::remove_file(&temporary).await;
            return fail(
                actix_web::http::StatusCode::PAYLOAD_TOO_LARGE,
                "blob too large",
            );
        }
        if file.write_all(&chunk).await.is_err() {
            let _ = fs::remove_file(&temporary).await;
            return unavailable();
        }
    }
    if file.flush().await.is_err() {
        let _ = fs::remove_file(&temporary).await;
        return unavailable();
    }
    drop(file);
    if fs::rename(&temporary, &file_path).await.is_err() {
        let _ = fs::remove_file(&temporary).await;
        return unavailable();
    }
    if sqlx::query("UPDATE scsi_components SET blob_size = $1, status = 'uploading' WHERE id = $2")
        .bind(size as i64)
        .bind(id)
        .execute(&state.db)
        .await
        .is_err()
    {
        return unavailable();
    }
    HttpResponse::Ok().finish()
}

async fn route(
    state: web::Data<State>,
    request: HttpRequest,
    mut payload: web::Payload,
) -> HttpResponse {
    let host = request
        .connection_info()
        .host()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if host.starts_with("storage.hac.lp1.scsi.") || host.starts_with("storage.lp1.scsi.") {
        return storage(&state, &request, &mut payload).await;
    }
    if host.starts_with("scsi-download.") {
        return blob(&state, &request, &mut payload, Method::GET).await;
    }
    if host.starts_with("scsi-upload.") {
        return blob(&state, &request, &mut payload, Method::PUT).await;
    }
    if (host.starts_with("policy.hac.lp1.scsi.") || host.starts_with("scsi-policy-lp1.cdn."))
        && request.method() == Method::GET
        && (request
            .path()
            .starts_with("/api/console/v2/application_policy/")
            || request.path().starts_with("/api/nx/v1/application_policy/")
            || request.path().starts_with("/api/nx/v2/application_policy/"))
    {
        return HttpResponse::Ok().json(json!({"policy_type": "ALL_OK"}));
    }
    HttpResponse::NotFound().finish()
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    let database_url = env::var("MYSTIKO_SCSI_DATABASE_URL")
        .map_err(|_| io::Error::other("MYSTIKO_SCSI_DATABASE_URL is required"))?;
    let key_path = env::var("MYSTIKO_SCSI_PUBLIC_KEY_FILE")
        .map_err(|_| io::Error::other("MYSTIKO_SCSI_PUBLIC_KEY_FILE is required"))?;
    let pem = fs::read_to_string(key_path).await?;
    let public_key = RsaPublicKey::from_public_key_pem(&pem)
        .or_else(|_| RsaPublicKey::from_pkcs1_pem(&pem))
        .map_err(io::Error::other)?;
    let url_key = env::var("MYSTIKO_SCSI_URL_KEY")
        .map_err(|_| io::Error::other("MYSTIKO_SCSI_URL_KEY is required"))?;
    if url_key.len() < 32 {
        return Err(io::Error::other(
            "MYSTIKO_SCSI_URL_KEY must be at least 32 bytes",
        ));
    }
    let download_origin = env::var("MYSTIKO_SCSI_DOWNLOAD_ORIGIN")
        .unwrap_or_else(|_| "https://scsi-download.lp1.scsi.srv.mystiko.ink".to_owned());
    let upload_origin = env::var("MYSTIKO_SCSI_UPLOAD_ORIGIN")
        .unwrap_or_else(|_| "https://scsi-upload.lp1.scsi.srv.mystiko.ink".to_owned());
    let data_dir = PathBuf::from(
        env::var("MYSTIKO_SCSI_DATA_DIR").unwrap_or_else(|_| "./scsi-data".to_owned()),
    );
    fs::create_dir_all(&data_dir).await?;
    let db = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .map_err(io::Error::other)?;
    sqlx::migrate!("./migrations")
        .run(&db)
        .await
        .map_err(io::Error::other)?;
    let state = web::Data::new(State {
        db,
        public_key,
        jwt_issuer: env::var("MYSTIKO_SCSI_JWT_ISSUER").ok(),
        jwt_audience: env::var("MYSTIKO_SCSI_JWT_AUDIENCE").ok(),
        default_key_seed_package: env::var("MYSTIKO_SCSI_DEFAULT_KEY_SEED_PACKAGE")
            .ok()
            .filter(|value| !value.is_empty()),
        url_key: url_key.into_bytes(),
        data_dir,
        download_origin: download_origin.trim_end_matches('/').to_owned(),
        upload_origin: upload_origin.trim_end_matches('/').to_owned(),
    });
    let listen = env::var("MYSTIKO_SCSI_LISTEN").unwrap_or_else(|_| "127.0.0.1:8083".to_owned());
    HttpServer::new(move || {
        App::new()
            .app_data(state.clone())
            .default_service(web::to(route))
    })
    .bind(listen)?
    .run()
    .await
}
