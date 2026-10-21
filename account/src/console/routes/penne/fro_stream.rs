// penne frontend stream: basically delivers presence updates to friends and whatnot.
// cant you just use xmpp nintendo...

use crate::console::*;
use std::collections::VecDeque;

use super::wire;

struct FroSession {
    payload: web::Payload,
    buffer: Vec<u8>,
    outgoing: VecDeque<Vec<u8>>,
    db: PgPool,
    console: web::Data<ConsoleState>,
    user_id: String,
    penne_id: String,
    account_id: String,
    session_id: Uuid,
    events: tokio::sync::broadcast::Receiver<PresenceEvent>,
    heartbeat: tokio::time::Interval,
}

impl FroSession {
    async fn receive_frame(&mut self, frame: &[u8]) {
        let Some(message) = wire::Message::parse(frame) else {
            eprintln!("penne-fro rejected malformed frame user={}", self.user_id);
            return;
        };
        let now = Utc::now().timestamp() as u64;
        match message.kind() {
            Some(6) => self.outgoing.push_back(wire::channel_ready(now)),
            Some(4) => self.outgoing.push_back(wire::subscribed(now)),
            Some(27) => {
                let Some(update) = message.presence() else {
                    eprintln!(
                        "penne-fro rejected malformed presence user={}",
                        self.user_id
                    );
                    return;
                };
                if update.user_id != self.user_id {
                    eprintln!(
                        "penne-fro rejected mismatched presence user={}",
                        self.user_id
                    );
                    return;
                }
                let row: sqlx::Result<(DateTime<Utc>, Option<DateTime<Utc>>)> = sqlx::query_as(
                    "INSERT INTO console_presence (baas_user_id, session_id, state, extras, updated_at, expires_at) VALUES ($1, $2, $3, $4, now(), now() + interval '90 seconds') ON CONFLICT (baas_user_id) DO UPDATE SET session_id = EXCLUDED.session_id, state = EXCLUDED.state, extras = EXCLUDED.extras, updated_at = now(), expires_at = EXCLUDED.expires_at RETURNING updated_at, logout_at",
                )
                .bind(&self.user_id)
                .bind(self.session_id)
                .bind(&update.state)
                .bind(&update.extras)
                .fetch_one(&self.db)
                .await;
                match row {
                    Ok((updated_at, logout_at)) => {
                        let presence = json!({
                            "userId":self.user_id,"state":update.state,"extras":update.extras,
                            "pf":1,"updatedAt":updated_at.timestamp(),
                            "logoutAt":logout_at.map(|value| value.timestamp()).unwrap_or(0)
                        });
                        let _ = self.console.presence_events.send(PresenceEvent {
                            user_id: self.user_id.clone(),
                            presence,
                        });
                        self.outgoing.push_back(wire::acknowledged(
                            now,
                            &self.user_id,
                            &update.device_account_id,
                        ));
                        eprintln!(
                            "penne-fro presence user={} state={}",
                            self.user_id, update.state
                        );
                    }
                    Err(err) => eprintln!(
                        "penne-fro presence storage failed user={}: {err}",
                        self.user_id
                    ),
                }
            }
            Some(17 | 9 | 8 | 13 | 33) => {}
            Some(kind) => eprintln!(
                "penne-fro unhandled message user={} kind={kind}",
                self.user_id
            ),
            None => eprintln!("penne-fro missing message kind user={}", self.user_id),
        }
    }

    async fn receive_event(&mut self, event: PresenceEvent) {
        if event.user_id == self.user_id {
            return;
        }
        let friendship: sqlx::Result<Option<(i64,)>> = sqlx::query_as(
            "SELECT 1::bigint FROM console_profiles source JOIN console_profiles recipient ON recipient.baas_user_id = $1 JOIN friendships f ON f.pid_low = LEAST(source.pid, recipient.pid) AND f.pid_high = GREATEST(source.pid, recipient.pid) WHERE source.baas_user_id = $2 LIMIT 1",
        )
        .bind(&self.user_id)
        .bind(&event.user_id)
        .fetch_optional(&self.db)
        .await;
        match friendship {
            Ok(Some(_)) => {
                let now = Utc::now().timestamp() as u64;
                let notification = json!({
                    "value":event.presence,"createdAt":now,"type":"presence_updated"
                });
                self.outgoing.push_back(wire::notification(
                    now,
                    &random_token(20),
                    &notification,
                    &self.penne_id,
                    &self.account_id,
                    &self.user_id,
                ));
            }
            Ok(None) => {}
            Err(err) => eprintln!(
                "penne-fro friendship lookup failed user={}: {err}",
                self.user_id
            ),
        }
    }

    async fn close_presence(&self) {
        let row: sqlx::Result<Option<(Value, DateTime<Utc>)>> = sqlx::query_as(
            "UPDATE console_presence SET state = 'OFFLINE', logout_at = now(), updated_at = now(), expires_at = now() WHERE baas_user_id = $1 AND session_id = $2 RETURNING extras, logout_at",
        )
        .bind(&self.user_id)
        .bind(self.session_id)
        .fetch_optional(&self.db)
        .await;
        match row {
            Ok(Some((extras, logout_at))) => {
                let presence = json!({
                    "userId":self.user_id,"state":"OFFLINE","extras":extras,
                    "pf":1,"updatedAt":logout_at.timestamp(),"logoutAt":logout_at.timestamp()
                });
                let _ = self.console.presence_events.send(PresenceEvent {
                    user_id: self.user_id.clone(),
                    presence,
                });
            }
            Ok(None) => {}
            Err(err) => eprintln!(
                "penne-fro offline update failed user={}: {err}",
                self.user_id
            ),
        }
    }
}

pub(crate) async fn fro_stream(
    request: HttpRequest,
    payload: web::Payload,
    state: web::Data<State>,
    console: web::Data<ConsoleState>,
) -> HttpResponse {
    let hostname = host(&request);
    if request.method() != Method::POST
        || !hostname.starts_with("fro-")
        || !(hostname.ends_with(".hac.lp1.penne.srv.nintendo.net")
            || hostname.ends_with(".hac.lp1.penne.srv.mystiko.ink"))
    {
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "route not found");
    }
    let Some(ticket) = bearer(&request) else {
        return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "ticket required");
    };
    let linked: sqlx::Result<Option<(String, String, String)>> = sqlx::query_as(
        "SELECT t.baas_user_id, t.penne_id, l.account_id FROM penne_tickets t JOIN penne_links l ON l.penne_id = t.penne_id AND l.baas_user_id = t.baas_user_id WHERE t.ticket_hash = $1 AND t.expires_at > now()",
    )
    .bind(token_hash(ticket))
    .fetch_optional(&state.db)
    .await;
    let (user_id, penne_id, account_id) = match linked {
        Ok(Some(value)) => value,
        Ok(None) => return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid ticket"),
        Err(err) => {
            eprintln!("penne-fro ticket lookup failed: {err}");
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "penne unavailable",
            );
        }
    };
    eprintln!("penne-fro connected user={} host={hostname}", user_id);
    let mut outgoing = VecDeque::new();
    outgoing.push_back(wire::hello(Utc::now().timestamp() as u64));
    let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(30));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    heartbeat.tick().await;
    let session = FroSession {
        payload,
        buffer: Vec::new(),
        outgoing,
        db: state.db.clone(),
        events: console.presence_events.subscribe(),
        console,
        user_id,
        penne_id,
        account_id,
        session_id: Uuid::new_v4(),
        heartbeat,
    };
    let stream = futures_util::stream::unfold(session, |mut session| async move {
        loop {
            if let Some(frame) = session.outgoing.pop_front() {
                return Some((Ok::<_, std::io::Error>(web::Bytes::from(frame)), session));
            }
            tokio::select! {
                chunk = session.payload.next() => {
                    match chunk {
                        Some(Ok(bytes)) => {
                            session.buffer.extend_from_slice(&bytes);
                            loop {
                                if session.buffer.len() < 4 { break; }
                                let size = u32::from_le_bytes(session.buffer[..4].try_into().unwrap()) as usize;
                                if size > 65_536 {
                                    eprintln!("penne-fro oversized frame user={}", session.user_id);
                                    session.close_presence().await;
                                    return None;
                                }
                                if session.buffer.len() < size + 4 { break; }
                                let frame = session.buffer[4..size + 4].to_vec();
                                session.buffer.drain(..size + 4);
                                session.receive_frame(&frame).await;
                            }
                        }
                        Some(Err(err)) => {
                            eprintln!("penne-fro request stream failed user={}: {err}", session.user_id);
                            session.close_presence().await;
                            return None;
                        }
                        None => {
                            session.close_presence().await;
                            return None;
                        }
                    }
                }
                event = session.events.recv() => {
                    match event {
                        Ok(event) => session.receive_event(event).await,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(count)) => {
                            eprintln!("penne-fro notification backlog user={} skipped={count}", session.user_id);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                    }
                }
                _ = session.heartbeat.tick() => {
                    session.outgoing.push_back(wire::heartbeat(Utc::now().timestamp() as u64));
                }
            }
        }
    });
    HttpResponse::Ok()
        .insert_header(("X-Accel-Buffering", "no"))
        .content_type("application/octet-stream")
        .streaming(stream)
}
