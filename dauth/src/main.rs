/*
    MystikoNX DAuth: authenticates devices and allows them to access network services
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

use actix_web::{App, HttpRequest, HttpResponse, HttpServer, web};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use rsa::{
    RsaPrivateKey,
    pkcs1v15::SigningKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding},
    signature::{SignatureEncoding, Signer},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use std::{env, fs, io, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf, sync::Arc};
use uuid::Uuid;

struct State {
    device_key: RsaPrivateKey,
    application_key: RsaPrivateKey,
    device_id: String,
    serial: String,
}

#[derive(Deserialize)]
struct TokenRequest {
    #[serde(default)]
    token_requests: Vec<TokenEntry>,
}

#[derive(Deserialize)]
struct TokenEntry {
    client_id: String,
    #[serde(default)]
    vendor_id: String,
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn rand_b64(length: usize) -> String {
    let mut bytes = vec![0; length];
    OsRng.fill_bytes(&mut bytes);
    b64(&bytes)
}

fn jwt(key: &RsaPrivateKey, kid: &str, jku: &str, payload: Value) -> String {
    let header = json!({"alg":"RS256","typ":"JWT","kid":kid,"jku":jku});
    let input = format!(
        "{}.{}",
        b64(header.to_string().as_bytes()),
        b64(payload.to_string().as_bytes())
    );
    let signature = SigningKey::<Sha256>::new(key.clone()).sign(input.as_bytes());
    format!("{input}.{}", b64(&signature.to_bytes()))
}

fn jwks(key: &RsaPrivateKey, kid: &str) -> Value {
    use rsa::traits::PublicKeyParts;
    let public = key.to_public_key();
    json!({"keys":[{"kty":"RSA","use":"sig","alg":"RS256","kid":kid,"n":b64(&public.n().to_bytes_be()),"e":b64(&public.e().to_bytes_be())}]})
}

fn device_token(state: &State, client_id: &str) -> String {
    let now = chrono::Utc::now().timestamp();
    jwt(
        &state.device_key,
        "mystiko-device-1",
        "https://dcert-lp1.ndas.srv.nintendo.net/keys",
        json!({"sub":state.device_id,"iss":"dauth-lp1.ndas.srv.nintendo.net","aud":client_id,"iat":now,"exp":now+86400,"jti":Uuid::new_v4(),"nintendo":{"sn":state.serial,"pc":"HAC","dt":"NX Prod 1","ist":false}}),
    )
}

fn application_token(state: &State, application_id: &str, version: &str) -> String {
    let now = chrono::Utc::now().timestamp();
    jwt(
        &state.application_key,
        "mystiko-application-1",
        "https://acert-lp1.ndas.srv.nintendo.net/keys",
        json!({"sub":application_id,"iss":"aauth-lp1.ndas.srv.nintendo.net","iat":now,"exp":now+86400,"jti":Uuid::new_v4(),"typ":"application_auth_token","dvc":{"di":state.device_id,"sn":state.serial},"nintendo":{"ai":application_id,"av":version,"at":now,"edi":rand_b64(61),"esv":rand_b64(33),"tbn":rand_b64(16),"tbh":rand_b64(32),"di":state.device_id,"sn":state.serial,"pc":"HAC","dt":"NX Prod 1","ist":false}}),
    )
}

fn contents_token(state: &State, application_id: &str) -> String {
    let now = chrono::Utc::now().timestamp();
    jwt(
        &state.application_key,
        "mystiko-application-1",
        "https://acert-lp1.ndas.srv.nintendo.net/keys",
        json!({"sub":application_id,"iss":"dragons.hac.lp1.dragons.nintendo.net","iat":now,"exp":now+86400,"jti":Uuid::new_v4(),"typ":"contents_authorization_token","nintendo":{"ai":application_id,"di":state.device_id,"sn":state.serial}}),
    )
}

async fn route_inner(
    state: web::Data<Arc<State>>,
    request: HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    let host = request
        .connection_info()
        .host()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let path = request.path();
    let method = request.method().as_str();
    if method == "GET" && path == "/keys" && host.starts_with("dcert") {
        return HttpResponse::Ok().json(jwks(&state.device_key, "mystiko-device-1"));
    }
    if method == "GET" && path == "/keys" && host.starts_with("acert") {
        return HttpResponse::Ok().json(jwks(&state.application_key, "mystiko-application-1"));
    }
    if method == "POST" && host.starts_with("dauth") && path == "/v8/challenge" {
        return HttpResponse::Ok().json(json!({"challenge":rand_b64(35),"data":rand_b64(16)}));
    }
    if method == "POST" && host.starts_with("dauth") && path == "/v8/device_auth_tokens" {
        let Ok(parsed) = serde_json::from_slice::<TokenRequest>(&body) else {
            return HttpResponse::BadRequest().finish();
        };
        let results: Vec<Value> = parsed.token_requests.iter().map(|entry| json!({"client_id":entry.client_id,"device_auth_token":device_token(&state,&entry.client_id),"expires_in":86400})).collect();
        return HttpResponse::Ok().json(json!({"results":results}));
    }
    if method == "POST" && host.starts_with("dauth") && path == "/v8/edge_tokens" {
        let Ok(parsed) = serde_json::from_slice::<TokenRequest>(&body) else {
            return HttpResponse::BadRequest().finish();
        };
        let expiry = chrono::Utc::now().timestamp() + 86400;
        let results: Vec<Value> = parsed.token_requests.iter().map(|entry| json!({"client_id":entry.client_id,"vendor_id":entry.vendor_id,"dtoken":format!("exp={expiry}~acl=%2F%2A~data=sub={}.sn={}.pc=HAC.id={}~hmac={}{}",state.device_id,state.serial,Uuid::new_v4(),Uuid::new_v4().simple(),Uuid::new_v4().simple()),"expires_in":86400})).collect();
        return HttpResponse::Ok().json(json!({"results":results}));
    }
    if method == "POST" && host.starts_with("aauth") && path == "/v5/application_auth_token" {
        let fields: std::collections::HashMap<String, String> =
            serde_urlencoded::from_bytes(&body).unwrap_or_default();
        let application_id = fields
            .get("application_id")
            .map(String::as_str)
            .unwrap_or_default();
        let version = fields
            .get("application_version")
            .map(String::as_str)
            .unwrap_or_default();
        if application_id.is_empty() {
            return HttpResponse::BadRequest().finish();
        }
        return HttpResponse::Ok().json(json!({"expires_in":86400,"application_auth_token":application_token(&state,application_id,version),"settings":[]}));
    }
    if method == "POST"
        && host.starts_with("dragons")
        && path == "/v2/contents_authorization_token_for_aauth/issue"
    {
        let application_id = request
            .headers()
            .get("Nintendo-Application-Id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        return HttpResponse::Ok()
            .json(json!({"contents_authorization_token":contents_token(&state,application_id)}));
    }
    if method == "PUT" && host.starts_with("dragons") && path == "/v2/penne_id" {
        return HttpResponse::Ok()
            .json(json!({"id":format!("nxd{}",Uuid::new_v4()),"password":rand_b64(24)}));
    }
    if method == "POST"
        && host.starts_with("dragons")
        && matches!(
            path,
            "/v2/elicense_archives/publish" | "/v2/rights/publish_device_linked_elicenses"
        )
    {
        return HttpResponse::Ok().json(json!({"elicense_archives":[]}));
    }
    if method == "POST" && host.starts_with("dragons") && path == "/v2/elicenses/exercise" {
        return HttpResponse::Ok().finish();
    }
    if method == "GET" && host.starts_with("dragons") && path == "/v2/elicenses/migration_state" {
        return HttpResponse::Ok().json(json!({"state":"COMPLETED","migration_state":"NONE"}));
    }
    HttpResponse::NotFound().json(json!({}))
}

async fn route(
    state: web::Data<Arc<State>>,
    request: HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    let mut response = route_inner(state, request, body).await;
    response.head_mut().set_camel_case_headers(true);
    response
}

fn load_key(path: PathBuf) -> io::Result<RsaPrivateKey> {
    if path.exists() {
        return RsaPrivateKey::from_pkcs8_pem(&fs::read_to_string(&path)?)
            .map_err(io::Error::other);
    }
    let key = RsaPrivateKey::new(&mut OsRng, 2048).map_err(io::Error::other)?;
    let pem = key.to_pkcs8_pem(LineEnding::LF).map_err(io::Error::other)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(pem.as_bytes())?;
    Ok(key)
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    let data_dir =
        PathBuf::from(env::var("MYSTIKO_DAUTH_DATA_DIR").unwrap_or_else(|_| "./data".to_owned()));
    fs::create_dir_all(&data_dir)?;
    let state = Arc::new(State {
        device_key: load_key(data_dir.join("device_signing.pem"))?,
        application_key: load_key(data_dir.join("application_signing.pem"))?,
        device_id: env::var("MYSTIKO_DEVICE_ID").unwrap_or_else(|_| "4d595354494b4f01".to_owned()),
        serial: env::var("MYSTIKO_SERIAL").unwrap_or_else(|_| "MYSTIKO00000001".to_owned()),
    });
    let listen = env::var("MYSTIKO_DAUTH_LISTEN").unwrap_or_else(|_| "127.0.0.1:8081".to_owned());
    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(state.clone()))
            .app_data(web::PayloadConfig::new(1024 * 1024))
            .default_service(web::to(route))
    })
    .bind(listen)?
    .run()
    .await
}
