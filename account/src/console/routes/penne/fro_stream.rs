// penne frontend stream: basically delivers presence updates to friends and whatnot.
// cant you just use xmpp nintendo...

use crate::console::*;
use std::collections::{HashMap, VecDeque};

use super::wire;

struct FroSession {
    payload: web::Payload,
    buffer: Vec<u8>,
    outgoing: VecDeque<Vec<u8>>,
    db: PgPool,
    console: web::Data<ConsoleState>,
    user_id: String,
    penne_id: String,
    device_subject: String,
    active_users: HashMap<String, String>,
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
                let linked: sqlx::Result<bool> = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM penne_links WHERE baas_user_id = $1 AND device_subject = $2 AND penne_id = $3)",
                )
                .bind(&update.user_id)
                .bind(&self.device_subject)
                .bind(&self.penne_id)
                .fetch_one(&self.db)
                .await;
                if !matches!(linked, Ok(true)) {
                    eprintln!(
                        "penne-fro session={} rejected presence ticket_user={} claimed_user={} device_account={} linked={:?}",
                        self.session_id,
                        self.user_id,
                        update.user_id,
                        update.device_account_id,
                        linked
                    );
                    return;
                }
                let canonical_user: sqlx::Result<Option<String>> = sqlx::query_scalar(
                    "SELECT p.baas_user_id FROM console_devices d JOIN console_profiles p ON p.pid = d.pid WHERE d.id = $1",
                )
                .bind(&update.device_account_id)
                .fetch_optional(&self.db)
                .await;
                let canonical_user = match canonical_user {
                    Ok(Some(user_id)) => user_id,
                    Ok(None)
                        if baas_device_matches(
                            &self.db,
                            &update.user_id,
                            &update.device_account_id,
                        )
                        .await =>
                    {
                        update.user_id.clone()
                    }
                    Ok(None) | Err(_) => {
                        eprintln!(
                            "penne-fro session={} rejected presence claimed_user={} device_account={} reason=device_not_linked",
                            self.session_id, update.user_id, update.device_account_id
                        );
                        return;
                    }
                };
                if canonical_user != update.user_id {
                    eprintln!(
                        "penne-fro session={} presence mapped claimed_user={} canonical_user={} device_account={}",
                        self.session_id, update.user_id, canonical_user, update.device_account_id
                    );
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
                .bind(&canonical_user)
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
                            canonical_user,
                            update.state,
                            updated_at.timestamp()
                        );
                        let presence = json!({
                            "userId":canonical_user,"state":update.state,"extras":update.extras,
                            "pf":1,"updatedAt":updated_at.timestamp(),
                            "logoutAt":logout_at.map(|value| value.timestamp()).unwrap_or(0)
                        });
                        let first_presence = self
                            .active_users
                            .insert(update.user_id.clone(), canonical_user.clone())
                            .is_none();
                        match self.console.publish_presence(&self.db, canonical_user.clone(), presence).await {
                            Ok(receivers) => eprintln!(
                                "penne-fro session={} user={} presence broadcast local_receivers={}",
                                self.session_id, canonical_user, receivers
                            ),
                            Err(err) => eprintln!(
                                "penne-fro session={} user={} presence notification failed: {err}",
                                self.session_id, canonical_user
                            ),
                        }
                        self.outgoing.push_back(wire::acknowledged(
                            now,
                            &update.user_id,
                            &update.device_account_id,
                        ));
                        eprintln!(
                            "penne-fro session={} user={} presence ack queued device_account={}",
                            self.session_id, update.user_id, update.device_account_id
                        );
                        if first_presence {
                            self.send_presence_snapshot(&update.user_id, &canonical_user)
                                .await;
                        }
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
        let recipients: Vec<(String, String)> = self
            .active_users
            .iter()
            .map(|(recipient_id, canonical_user)| (recipient_id.clone(), canonical_user.clone()))
            .collect();
        for (recipient_id, canonical_user) in recipients {
            if canonical_user == event.user_id {
                continue;
            }
            self.send_presence_to_recipient(&recipient_id, &canonical_user, &event)
                .await;
        }
    }

    async fn send_presence_to_recipient(
        &mut self,
        recipient_id: &str,
        canonical_user: &str,
        event: &PresenceEvent,
    ) {
        let friendship: sqlx::Result<Option<(String, String)>> = sqlx::query_as(
                "SELECT link.account_id, link.penne_id FROM penne_links link JOIN console_profiles recipient ON recipient.baas_user_id = $4 JOIN console_profiles source ON source.baas_user_id = $2 JOIN friendships f ON f.pid_low = LEAST(source.pid, recipient.pid) AND f.pid_high = GREATEST(source.pid, recipient.pid) WHERE link.baas_user_id = $1 AND link.device_subject = $3 AND link.penne_id = $5 LIMIT 1",
            )
            .bind(recipient_id)
            .bind(&event.user_id)
            .bind(&self.device_subject)
            .bind(canonical_user)
            .bind(&self.penne_id)
            .fetch_optional(&self.db)
            .await;
        match friendship {
            Ok(Some((account_id, penne_id))) => {
                let now = Utc::now().timestamp() as u64;
                let notification = json!({
                    "value":event.presence,"createdAt":now,"type":"presence_updated"
                });
                self.outgoing.push_back(wire::notification(
                    now,
                    &random_token(20),
                    &notification,
                    &penne_id,
                    &account_id,
                    recipient_id,
                ));
                eprintln!(
                    "penne-fro session={} recipient={} presence notification queued source={} queue_depth={}",
                    self.session_id,
                    recipient_id,
                    event.user_id,
                    self.outgoing.len()
                );
            }
            Ok(None) => eprintln!(
                "penne-fro session={} recipient={} presence event skipped source={} reason=not_friends",
                self.session_id, recipient_id, event.user_id
            ),
            Err(err) => eprintln!(
                "penne-fro session={} recipient={} friendship lookup failed source={}: {err}",
                self.session_id, recipient_id, event.user_id
            ),
        }
    }

    async fn send_presence_snapshot(&mut self, recipient_id: &str, canonical_user: &str) {
        let friend_pids: sqlx::Result<Vec<i64>> = sqlx::query_scalar(
            "SELECT CASE WHEN f.pid_low = recipient.pid THEN f.pid_high ELSE f.pid_low END FROM friendships f JOIN console_profiles recipient ON recipient.baas_user_id = $1 WHERE f.pid_low = recipient.pid OR f.pid_high = recipient.pid LIMIT 300",
        )
        .bind(canonical_user)
        .fetch_all(&self.db)
        .await;
        let friend_pids = match friend_pids {
            Ok(value) => value,
            Err(err) => {
                eprintln!(
                    "penne-fro session={} recipient={} snapshot lookup failed: {err}",
                    self.session_id, canonical_user
                );
                return;
            }
        };
        for pid in friend_pids {
            let friend = match identity(&self.db, pid).await {
                Ok(Some(value)) => value,
                Ok(None) => continue,
                Err(err) => {
                    eprintln!(
                        "penne-fro session={} recipient={} snapshot identity failed pid={pid}: {err}",
                        self.session_id, canonical_user
                    );
                    continue;
                }
            };
            let presence = match friend_presence(&self.db, &friend).await {
                Ok(Some(value)) => value,
                Ok(None) => continue,
                Err(err) => {
                    eprintln!(
                        "penne-fro session={} recipient={} snapshot presence failed pid={pid}: {err}",
                        self.session_id, canonical_user
                    );
                    continue;
                }
            };
            let event = PresenceEvent {
                user_id: friend.baas_user_id,
                presence,
            };
            self.send_presence_to_recipient(recipient_id, canonical_user, &event)
                .await;
        }
    }

    async fn close_presence(&self) {
        for user_id in self.active_users.values() {
            let row: sqlx::Result<Option<(Value, DateTime<Utc>)>> = sqlx::query_as(
            "UPDATE console_presence SET state = 'OFFLINE', logout_at = now(), updated_at = now(), expires_at = now() WHERE baas_user_id = $1 AND session_id = $2 RETURNING extras, logout_at",
        )
        .bind(user_id)
        .bind(self.session_id)
        .fetch_optional(&self.db)
        .await;
            match row {
                Ok(Some((extras, logout_at))) => {
                    eprintln!(
                        "penne-fro session={} user={} offline presence stored at={}",
                        self.session_id,
                        user_id,
                        logout_at.timestamp()
                    );
                    let presence = json!({
                        "userId":user_id,"state":"OFFLINE","extras":extras,
                        "pf":1,"updatedAt":logout_at.timestamp(),"logoutAt":logout_at.timestamp()
                    });
                    match self.console.publish_presence(&self.db, user_id.clone(), presence).await {
                        Ok(receivers) => eprintln!(
                            "penne-fro session={} user={} offline presence broadcast local_receivers={}",
                            self.session_id, user_id, receivers
                        ),
                        Err(err) => eprintln!(
                            "penne-fro session={} user={} offline presence notification failed: {err}",
                            self.session_id, user_id
                        ),
                    }
                }
                Ok(None) => eprintln!(
                    "penne-fro session={} user={} offline presence skipped reason=session_replaced_or_no_presence",
                    self.session_id, user_id
                ),
                Err(err) => eprintln!(
                    "penne-fro session={} user={} offline update failed: {err}",
                    self.session_id, user_id
                ),
            }
        }
    }

    async fn refresh_presence(&self) {
        if self.active_users.is_empty() {
            return;
        }
        let users: Vec<&str> = self.active_users.values().map(String::as_str).collect();
        match sqlx::query(
            "UPDATE console_presence SET expires_at = now() + interval '90 seconds' WHERE session_id = $1 AND baas_user_id = ANY($2)",
        )
        .bind(self.session_id)
        .bind(&users)
        .execute(&self.db)
        .await
        {
            Ok(result) => eprintln!(
                "penne-fro session={} presence lease refreshed users={}",
                self.session_id,
                result.rows_affected()
            ),
            Err(err) => eprintln!(
                "penne-fro session={} presence lease refresh failed: {err}",
                self.session_id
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
    let linked: sqlx::Result<Option<(String, String, String, String)>> = sqlx::query_as(
        "SELECT l.baas_user_id, t.penne_id, l.account_id, t.device_subject FROM penne_tickets t JOIN penne_links l ON l.penne_id = t.penne_id AND l.device_subject = t.device_subject WHERE t.ticket_hash = $1 AND t.expires_at > now() LIMIT 1",
    )
    .bind(token_hash(ticket))
    .fetch_optional(&state.db)
    .await;
    let (user_id, penne_id, account_id, device_subject) = match linked {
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
        device_subject,
        active_users: HashMap::new(),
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
                            let recipients: Vec<(String, String)> = session.active_users.iter().map(|(recipient, user)| (recipient.clone(), user.clone())).collect();
                            for (recipient, user) in recipients {
                                session.send_presence_snapshot(&recipient, &user).await;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            eprintln!("penne-fro session={} user={} notification bus closed", session.session_id, session.user_id);
                            return None;
                        }
                    }
                }
                _ = session.heartbeat.tick() => {
                    session.refresh_presence().await;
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
