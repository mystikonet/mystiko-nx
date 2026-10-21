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
    received_frames: u64,
    sent_frames: u64,
}

impl Drop for FroSession {
    fn drop(&mut self) {
        eprintln!(
            "penne-fro session={} user={} stream dropped received_frames={} sent_frames={} buffered_bytes={} queued_frames={}",
            self.session_id,
            self.user_id,
            self.received_frames,
            self.sent_frames,
            self.buffer.len(),
            self.outgoing.len()
        );
    }
}

impl FroSession {
    async fn receive_frame(&mut self, frame: &[u8]) {
        self.received_frames += 1;
        let Some(message) = wire::Message::parse(frame) else {
            eprintln!(
                "penne-fro session={} user={} incoming malformed frame_bytes={}",
                self.session_id,
                self.user_id,
                frame.len()
            );
            return;
        };
        let now = Utc::now().timestamp() as u64;
        eprintln!(
            "penne-fro session={} user={} incoming kind={:?} frame_bytes={}",
            self.session_id,
            self.user_id,
            message.kind(),
            frame.len()
        );
        match message.kind() {
            Some(6) => {
                self.outgoing.push_back(wire::channel_ready(now));
                eprintln!(
                    "penne-fro session={} user={} channel ready queued",
                    self.session_id, self.user_id
                );
            }
            Some(4) => {
                self.outgoing.push_back(wire::subscribed(now));
                eprintln!(
                    "penne-fro session={} user={} subscription acknowledged queued",
                    self.session_id, self.user_id
                );
            }
            Some(27) => {
                let Some(update) = message.presence() else {
                    eprintln!(
                        "penne-fro session={} user={} rejected malformed presence frame_bytes={}",
                        self.session_id,
                        self.user_id,
                        frame.len()
                    );
                    return;
                };
                if update.user_id != self.user_id {
                    let current: sqlx::Result<Option<(String,)>> = sqlx::query_as(
                        "SELECT baas_user_id FROM penne_links WHERE penne_id = $1 AND account_id = $2",
                    )
                    .bind(&self.penne_id)
                    .bind(&self.account_id)
                    .fetch_optional(&self.db)
                    .await;
                    match current {
                        Ok(Some((user_id,))) if user_id == update.user_id => {
                            eprintln!(
                                "penne-fro session={} identity updated old_user={} new_user={}",
                                self.session_id, self.user_id, user_id
                            );
                            self.user_id = user_id;
                        }
                        Ok(_) => {
                            eprintln!(
                                "penne-fro session={} rejected mismatched presence ticket_user={} claimed_user={}",
                                self.session_id, self.user_id, update.user_id
                            );
                            // return;
                        }
                        Err(err) => {
                            eprintln!(
                                "penne-fro session={} presence identity lookup failed: {err}",
                                self.session_id
                            );
                            return;
                        }
                    }
                }
                let friend_fields = update.extras.get("friends");
                eprintln!(
                    "penne-fro session={} user={} presence decoded state={} device_account={} app_id={} group_id={} app_field_bytes={} extras_keys={:?}",
                    self.session_id,
                    self.user_id,
                    update.state,
                    update.device_account_id,
                    friend_fields
                        .and_then(|value| value.get("appInfo:appId"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    friend_fields
                        .and_then(|value| value.get("appInfo:presenceGroupId"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    friend_fields
                        .and_then(|value| value.get("appField"))
                        .and_then(Value::as_str)
                        .map(str::len)
                        .unwrap_or(0),
                    update
                        .extras
                        .as_object()
                        .map(|value| value.keys().collect::<Vec<_>>())
                        .unwrap_or_default()
                );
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
                        eprintln!(
                            "penne-fro session={} user={} presence stored state={} updated_at={} expires_in_seconds=90",
                            self.session_id,
                            self.user_id,
                            update.state,
                            updated_at.timestamp()
                        );
                        let presence = json!({
                            "userId":self.user_id,"state":update.state,"extras":update.extras,
                            "pf":1,"updatedAt":updated_at.timestamp(),
                            "logoutAt":logout_at.map(|value| value.timestamp()).unwrap_or(0)
                        });
                        let receivers = self
                            .console
                            .broadcast_presence(self.user_id.clone(), presence);
                        eprintln!(
                            "penne-fro session={} user={} presence broadcast receivers={}",
                            self.session_id, self.user_id, receivers
                        );
                        self.outgoing.push_back(wire::acknowledged(
                            now,
                            &self.user_id,
                            &update.device_account_id,
                        ));
                        eprintln!(
                            "penne-fro session={} user={} presence ack queued device_account={}",
                            self.session_id, self.user_id, update.device_account_id
                        );
                    }
                    Err(err) => eprintln!(
                        "penne-fro session={} user={} presence storage failed: {err}",
                        self.session_id, self.user_id
                    ),
                }
            }
            Some(17 | 9 | 8 | 13 | 33) => {
                eprintln!(
                    "penne-fro session={} user={} incoming control kind={:?}",
                    self.session_id,
                    self.user_id,
                    message.kind()
                );
            }
            Some(kind) => eprintln!(
                "penne-fro session={} user={} unhandled message kind={kind}",
                self.session_id, self.user_id
            ),
            None => eprintln!(
                "penne-fro session={} user={} missing message kind",
                self.session_id, self.user_id
            ),
        }
    }

    async fn receive_event(&mut self, event: PresenceEvent) {
        // if event.user_id == self.user_id {
        //     eprintln!(
        //         "penne-fro session={} user={} presence event skipped reason=self",
        //         self.session_id, self.user_id
        //     );
        //     return;
        // }
        eprintln!(
            "penne-fro session={} user={} presence event received source={} state={}",
            self.session_id,
            self.user_id,
            event.user_id,
            event
                .presence
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
        );
        let friendship: sqlx::Result<Option<(i64,)>> = sqlx::query_as(
            "SELECT 1::bigint FROM console_profiles source JOIN console_profiles recipient ON recipient.baas_user_id = $1 JOIN friendships f ON f.pid_low = LEAST(source.pid, recipient.pid) AND f.pid_high = GREATEST(source.pid, recipient.pid) WHERE source.baas_user_id = $2 LIMIT 1",
        )
        .bind(&self.user_id)
        .bind(&event.user_id)
        .fetch_optional(&self.db)
        .await;
        match friendship {
            Ok(Some(_)) => {
                eprintln!(
                    "penne-fro session={} user={} friendship matched source={}",
                    self.session_id, self.user_id, event.user_id
                );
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
                eprintln!(
                    "penne-fro session={} user={} presence notification queued source={} queue_depth={}",
                    self.session_id,
                    self.user_id,
                    event.user_id,
                    self.outgoing.len()
                );
            }
            Ok(None) => eprintln!(
                "penne-fro session={} user={} presence event skipped source={} reason=not_friends",
                self.session_id, self.user_id, event.user_id
            ),
            Err(err) => eprintln!(
                "penne-fro session={} user={} friendship lookup failed source={}: {err}",
                self.session_id, self.user_id, event.user_id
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
                eprintln!(
                    "penne-fro session={} user={} offline presence stored at={}",
                    self.session_id,
                    self.user_id,
                    logout_at.timestamp()
                );
                let presence = json!({
                    "userId":self.user_id,"state":"OFFLINE","extras":extras,
                    "pf":1,"updatedAt":logout_at.timestamp(),"logoutAt":logout_at.timestamp()
                });
                let receivers = self
                    .console
                    .broadcast_presence(self.user_id.clone(), presence);
                eprintln!(
                    "penne-fro session={} user={} offline presence broadcast receivers={}",
                    self.session_id, self.user_id, receivers
                );
            }
            Ok(None) => eprintln!(
                "penne-fro session={} user={} offline presence skipped reason=session_replaced_or_no_presence",
                self.session_id, self.user_id
            ),
            Err(err) => eprintln!(
                "penne-fro session={} user={} offline update failed: {err}",
                self.session_id, self.user_id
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
    eprintln!(
        "penne-fro request host={} method={} version={:?} content_type={} content_length={:?} transfer_encoding={} authorization_present={}",
        hostname,
        request.method(),
        request.version(),
        request
            .headers()
            .get("Content-Type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or(""),
        request
            .headers()
            .get("Content-Length")
            .and_then(|value| value.to_str().ok()),
        request.headers().get("Transfer-Encoding").is_some(),
        request.headers().contains_key("Authorization")
    );
    if request.method() != Method::POST
        || !hostname.starts_with("fro-")
        || !(hostname.ends_with(".hac.lp1.penne.srv.nintendo.net")
            || hostname.ends_with(".hac.lp1.penne.srv.mystiko.ink"))
    {
        eprintln!(
            "penne-fro rejected route host={} method={}",
            hostname,
            request.method()
        );
        return json_error(actix_web::http::StatusCode::NOT_FOUND, "route not found");
    }
    let Some(ticket) = bearer(&request) else {
        eprintln!("penne-fro rejected ticket reason=missing_bearer host={hostname}");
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
        Ok(None) => {
            eprintln!(
                "penne-fro rejected ticket reason=not_found_expired_or_unlinked host={hostname}"
            );
            return json_error(actix_web::http::StatusCode::UNAUTHORIZED, "invalid ticket");
        }
        Err(err) => {
            eprintln!("penne-fro ticket lookup failed: {err}");
            return json_error(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                "penne unavailable",
            );
        }
    };
    let session_id = Uuid::new_v4();
    eprintln!(
        "penne-fro session={} connected user={} host={} penne_id={} account_id={}",
        session_id, user_id, hostname, penne_id, account_id
    );
    let mut outgoing = VecDeque::new();
    outgoing.push_back(wire::hello(Utc::now().timestamp() as u64));
    eprintln!(
        "penne-fro session={} user={} hello queued",
        session_id, user_id
    );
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
        session_id,
        heartbeat,
        received_frames: 0,
        sent_frames: 0,
    };
    let stream = futures_util::stream::unfold(session, |mut session| async move {
        loop {
            if let Some(frame) = session.outgoing.pop_front() {
                let kind = frame
                    .get(4..)
                    .and_then(wire::Message::parse)
                    .and_then(|message| message.kind());
                session.sent_frames += 1;
                eprintln!(
                    "penne-fro session={} user={} outgoing kind={:?} frame_bytes={} queue_depth={}",
                    session.session_id,
                    session.user_id,
                    kind,
                    frame.len(),
                    session.outgoing.len()
                );
                return Some((Ok::<_, std::io::Error>(web::Bytes::from(frame)), session));
            }
            tokio::select! {
                chunk = session.payload.next() => {
                    match chunk {
                        Some(Ok(bytes)) => {
                            eprintln!("penne-fro session={} user={} incoming chunk_bytes={} buffered_before={}", session.session_id, session.user_id, bytes.len(), session.buffer.len());
                            session.buffer.extend_from_slice(&bytes);
                            loop {
                                if session.buffer.len() < 4 { break; }
                                let size = u32::from_le_bytes(session.buffer[..4].try_into().unwrap()) as usize;
                                if size > 65_536 {
                                    eprintln!("penne-fro session={} user={} oversized frame announced_bytes={}", session.session_id, session.user_id, size);
                                    session.close_presence().await;
                                    return None;
                                }
                                if session.buffer.len() < size + 4 { break; }
                                let frame = session.buffer[4..size + 4].to_vec();
                                session.buffer.drain(..size + 4);
                                eprintln!("penne-fro session={} user={} complete frame_bytes={} buffered_remaining={}", session.session_id, session.user_id, size, session.buffer.len());
                                session.receive_frame(&frame).await;
                            }
                        }
                        Some(Err(err)) => {
                            eprintln!("penne-fro session={} user={} request stream failed: {err}", session.session_id, session.user_id);
                            session.close_presence().await;
                            return None;
                        }
                        None => {
                            eprintln!("penne-fro session={} user={} request stream ended buffered_bytes={}", session.session_id, session.user_id, session.buffer.len());
                            session.close_presence().await;
                            return None;
                        }
                    }
                }
                event = session.events.recv() => {
                    match event {
                        Ok(event) => session.receive_event(event).await,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(count)) => {
                            eprintln!("penne-fro session={} user={} notification backlog skipped={count}", session.session_id, session.user_id);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            eprintln!("penne-fro session={} user={} notification bus closed", session.session_id, session.user_id);
                            return None;
                        }
                    }
                }
                _ = session.heartbeat.tick() => {
                    eprintln!("penne-fro session={} user={} heartbeat queued", session.session_id, session.user_id);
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
