use super::fro_stream::Outbound;
use crate::console::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tokio::sync::mpsc;

#[derive(Default)]
pub(crate) struct Hub(Mutex<HashMap<Uuid, (String, mpsc::WeakSender<Outbound>)>>);

impl Hub {
    pub(super) fn attach(&self, key: Uuid, id: String, out: &mpsc::Sender<Outbound>) {
        self.0.lock().unwrap().insert(key, (id, out.downgrade()));
    }
    pub(super) fn detach(&self, key: Uuid) {
        self.0.lock().unwrap().remove(&key);
    }
    fn send(&self, targets: &HashSet<String>, frame: Vec<u8>) -> usize {
        self.0
            .lock()
            .unwrap()
            .values()
            .filter(|(id, _)| targets.contains(id))
            .filter_map(|(_, tx)| tx.upgrade())
            .filter(|tx| tx.try_send(frame.clone().into()).is_ok())
            .count()
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    id: String,
    user_id: String,
    kind: String,
    payload: serde_json::Map<String, Value>,
    topic: String,
    name: String,
    receivers: String,
    body: String,
    penne_id: String,
    dauth_user: String,
    notification_token: String,
}

async fn enqueue(db: &PgPool, mut input: Input) -> sqlx::Result<Value> {
    let reject =
        json!({"accepted":false,"duplicate":false,"outcome":"rejected_unknown_recipient","id":""});
    if input.user_id.is_empty()
        || !matches!(
            input.kind.as_str(),
            "presence_updated"
                | "friend_request_received"
                | "friend_request_authorized"
                | "friend_deleted"
                | "friend_invitation_received"
        )
    {
        return Ok(reject);
    }
    if input.id.is_empty() {
        input.id = Uuid::new_v4().simple().to_string();
    }
    input.payload.remove("type");
    input.payload.remove("id");
    let payload = Value::Object(input.payload);
    if payload.to_string().len() + json!(input.id).to_string().len() > 3900 {
        return Ok(
            json!({"accepted":false,"duplicate":false,"outcome":"message_too_large","id":input.id}),
        );
    }
    let source = payload["friendId"].as_str();
    let inserted=sqlx::query_as::<_,(bool,bool)>(
    "WITH recipient AS (SELECT pid FROM console_profiles WHERE baas_user_id=$1),
        sender AS (SELECT pid FROM console_profiles WHERE baas_user_id=$2),
        added AS (INSERT INTO penne_outbox(recipient_pid,source_pid,id,kind,payload)
            SELECT pid,(SELECT pid FROM sender),$3,$4,$5 FROM recipient
            ON CONFLICT DO NOTHING RETURNING 1)
        SELECT EXISTS(SELECT FROM added), EXISTS(SELECT FROM penne_outbox WHERE recipient_pid=recipient.pid AND id=$3) FROM recipient")
        .bind(input.user_id).bind(source).bind(&input.id).bind(&input.kind).bind(&payload).fetch_optional(db).await?;
    let Some((added, duplicate)) = inserted else {
        return Ok(reject);
    };
    Ok(
        json!({"accepted":added,"duplicate":duplicate,"outcome":if added{"persisted"}else if duplicate{"duplicate"}else{"rejected_queue_full"},"id":input.id}),
    )
}

async fn submit(db: &PgPool, hub: &Hub, op: &str, input: Input) -> sqlx::Result<HttpResponse> {
    let response = match op {
        "notifications" => enqueue(db, input).await?,
        "token-bindings" if !input.notification_token.is_empty() && !input.user_id.is_empty() => {
            let bound=sqlx::query("INSERT INTO penne_links(account_id,baas_user_id,device_subject,penne_id,password_hash)
                SELECT t.account_id,p.baas_user_id,r.device_subject,r.penne_id,r.password_hash FROM penne_notification_tokens t
                JOIN penne_registrations r USING(penne_id) JOIN console_profiles p ON p.baas_user_id=$2
                WHERE token_hash=$1 AND expires_at>now() AND revoked_at IS NULL
                ON CONFLICT(account_id) DO UPDATE SET penne_id=excluded.penne_id,password_hash=excluded.password_hash
                WHERE penne_links.device_subject=excluded.device_subject AND penne_links.baas_user_id=excluded.baas_user_id")
                .bind(token_hash(&input.notification_token)).bind(input.user_id).execute(db).await?.rows_affected()>0;
            json!({"bound":bound})
        }
        "topic-messages" | "device-messages" | "broadcasts" if !input.name.is_empty() => {
            let Some(frame) = super::wire::message(
                Utc::now().timestamp() as u64,
                &input.name,
                &input.body,
                "",
                &input.receivers,
            ) else {
                return Ok(HttpResponse::BadRequest().finish());
            };
            let ids:Vec<String>=match op{
                "topic-messages" if !input.topic.is_empty()=>sqlx::query_scalar("SELECT penne_id FROM penne_subscriptions JOIN penne_registrations USING(penne_id) WHERE topic=$1 AND revoked_at IS NULL").bind(input.topic.to_ascii_lowercase()).fetch_all(db).await?,
                "device-messages" if !input.penne_id.is_empty()||!input.dauth_user.is_empty()=>sqlx::query_scalar("SELECT penne_id FROM penne_registrations WHERE revoked_at IS NULL AND (penne_id=$1 OR ($1='' AND device_subject=$2)) ORDER BY created_at DESC LIMIT 1").bind(input.penne_id).bind(input.dauth_user).fetch_all(db).await?,
                "broadcasts"=>sqlx::query_scalar("SELECT penne_id FROM penne_registrations WHERE revoked_at IS NULL").fetch_all(db).await?,
                _=>return Ok(HttpResponse::BadRequest().finish())
            };
            let targets = ids.into_iter().collect::<HashSet<_>>();
            let n = hub.send(&targets, frame);
            match op {
                "topic-messages" => json!({"subscribers":targets.len(),"delivered":n}),
                "device-messages" => {
                    json!({"penne_id":targets.iter().next().map(String::as_str).unwrap_or_default(),"connections":n})
                }
                _ => json!({"connections":n}),
            }
        }
        _ => return Ok(HttpResponse::NotFound().finish()),
    };
    Ok(HttpResponse::Ok().json(response))
}

#[post("/v1/internal/penne/{operation}")]
pub(crate) async fn handle(
    request: HttpRequest,
    state: web::Data<State>,
    console: web::Data<ConsoleState>,
    input: web::Json<Input>,
) -> HttpResponse {
    if !crate::internal_allowed(&request, &state) {
        return HttpResponse::Unauthorized().finish();
    }
    let operation = request.match_info().get("operation").unwrap_or_default();
    submit(&state.db, &console.penne_hub, operation, input.into_inner())
        .await
        .unwrap_or_else(|e| {
            eprintln!("Penne submission failed: {e}");
            HttpResponse::ServiceUnavailable().finish()
        })
}
