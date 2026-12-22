use super::wire::{self, Action, PresenceUpdate};
use crate::console::*;
use std::collections::{HashMap, VecDeque};
use tokio::sync::mpsc;

pub(super) struct Outbound {
    frame: Vec<u8>,
    receipt: Option<Action>,
}
impl From<Vec<u8>> for Outbound {
    fn from(frame: Vec<u8>) -> Self {
        Self {
            frame,
            receipt: None,
        }
    }
}
struct FroSession {
    db: PgPool,
    console: web::Data<ConsoleState>,
    penne_id: String,
    device_subject: String,
    session_id: Uuid,
    ticket_hash: Vec<u8>,
    active_users: HashMap<String, String>,
    last_presence: HashMap<String, PresenceUpdate>,
    asleep: bool,
    outgoing: mpsc::Sender<Outbound>,
    pending: VecDeque<Delivery>,
}

#[derive(sqlx::FromRow)]
struct Delivery {
    recipient_pid: i64,
    account_id: String,
    id: String,
    kind: String,
    payload: Value,
    created: i64,
    source: Option<String>,
}

impl FroSession {
    async fn publish(&mut self, update: PresenceUpdate) -> sqlx::Result<()> {
        let linked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM penne_links l
               LEFT JOIN console_profiles p ON p.baas_user_id=l.baas_user_id
               WHERE l.baas_user_id=$1 AND l.device_subject=$2 AND l.penne_id=$3
               AND NOT EXISTS(SELECT FROM account_bans WHERE pid=p.pid)
               AND NOT EXISTS(SELECT FROM accounts WHERE pid=p.pid AND disabled))",
        )
        .bind(&update.user_id)
        .bind(&self.device_subject)
        .bind(&self.penne_id)
        .fetch_one(&self.db)
        .await?;
        if !linked {
            return Ok(());
        }
        if !baas_device_matches(&self.db, &update.user_id, &update.device_account_id).await {
            return Ok(());
        }
        let canonical = update.user_id.clone();
        let offline = update.state == "OFFLINE";
        if offline {
            self.last_presence.remove(&update.user_id);
        } else {
            self.last_presence
                .insert(update.user_id.clone(), update.clone());
            if self.asleep {
                return Ok(());
            }
        }
        let (updated,logout):(DateTime<Utc>,Option<DateTime<Utc>>)=sqlx::query_as(
        "INSERT INTO console_presence(baas_user_id,session_id,state,extras,updated_at,logout_at,expires_at)
        VALUES($1,$2,$3,$4,now(),CASE WHEN $3='OFFLINE' THEN now() END,now()+interval '90 seconds')
        ON CONFLICT(baas_user_id) DO UPDATE SET session_id=excluded.session_id,state=excluded.state,
        extras=excluded.extras,updated_at=now(),logout_at=COALESCE(excluded.logout_at,console_presence.logout_at),
        expires_at=excluded.expires_at RETURNING updated_at,logout_at")
        .bind(&canonical).bind(self.session_id).bind(&update.state).bind(&update.extras).fetch_one(&self.db).await?;
        let first = self
            .active_users
            .insert(update.user_id.clone(), canonical.clone())
            .is_none();
        let event = json!({"userId":canonical,"state":update.state,"extras":update.extras,"pf":1,
            "updatedAt":updated.timestamp(),"logoutAt":logout.map(|v|v.timestamp()).unwrap_or_default()});
        self.console
            .publish_presence(&self.db, canonical.clone(), event)
            .await?;
        if offline {
            self.active_users.remove(&update.user_id);
        } else if first {
            self.send_presence_snapshot(&update.user_id, &canonical)
                .await;
        }
        Ok(())
    }

    async fn receive_event(&self, event: PresenceEvent) {
        if self.asleep {
            return;
        }
        for (recipient, uid) in &self.active_users {
            if uid != &event.user_id {
                self.send_presence_to_recipient(recipient, uid, &event)
                    .await;
            }
        }
    }

    async fn send_presence_to_recipient(&self, recipient: &str, uid: &str, event: &PresenceEvent) {
        let account=sqlx::query_scalar::<_,String>(
        "SELECT l.account_id FROM penne_links l
         JOIN console_profiles r ON r.baas_user_id=$4 JOIN console_profiles s ON s.baas_user_id=$2
         JOIN friendships f ON f.pid_low=least(s.pid,r.pid) AND f.pid_high=greatest(s.pid,r.pid)
         WHERE l.baas_user_id=$1 AND l.device_subject=$3 AND l.penne_id=$5
         AND NOT EXISTS(SELECT FROM accounts WHERE pid IN(r.pid,s.pid) AND disabled)
         AND NOT EXISTS(SELECT FROM account_bans WHERE pid IN(r.pid,s.pid))
         AND NOT EXISTS(SELECT FROM penne_muted_presence WHERE recipient_pid=r.pid AND source_pid=s.pid)
         LIMIT 1").bind(recipient).bind(&event.user_id).bind(&self.device_subject).bind(uid).bind(&self.penne_id)
         .fetch_optional(&self.db).await;
        if let Ok(Some(account)) = account {
            let now = Utc::now().timestamp() as u64;
            let body = json!({"value":event.presence,"friendId":event.user_id,"id":Uuid::new_v4().to_string(),"createdAt":now,"type":"presence_updated"});
            if let Some(frame) = wire::notification(now, "presence_updated", &body, &account) {
                let _ = self.outgoing.send(frame.into()).await;
            }
        }
    }
    async fn send_presence_snapshot(&self, recipient_id: &str, canonical_user: &str) {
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
            "UPDATE console_presence SET state = 'OFFLINE', logout_at = now(), updated_at = now(), expires_at = now() + interval '90 seconds' WHERE state <> 'OFFLINE' AND baas_user_id = $1 AND session_id = $2 RETURNING extras, logout_at",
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
                    match self
                        .console
                        .publish_presence(&self.db, user_id.clone(), presence)
                        .await
                    {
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

impl FroSession {
    async fn dispatch_due(&mut self) -> sqlx::Result<()> {
        if self.asleep {
            return Ok(());
        }
        let due=sqlx::query_as::<_,Delivery>(
        "SELECT o.recipient_pid,l.account_id,o.id,o.kind,o.payload,extract(epoch FROM o.created_at)::bigint AS created,
            COALESCE(s.baas_user_id,lpad(to_hex(o.source_pid+1152921504606846976),16,'0')) AS source
         FROM penne_links l JOIN console_profiles p ON p.baas_user_id=l.baas_user_id
         JOIN penne_outbox o ON o.recipient_pid=p.pid
         LEFT JOIN console_profiles s ON s.pid=o.source_pid
         WHERE l.penne_id=$1 AND l.device_subject=$2 AND o.expires_at>now()
           AND NOT EXISTS(SELECT FROM account_bans WHERE pid IN(p.pid,o.source_pid))
           AND NOT EXISTS(SELECT FROM accounts WHERE pid IN(p.pid,o.source_pid) AND disabled)
           AND NOT EXISTS(SELECT FROM penne_receipts r WHERE r.recipient_pid=p.pid AND r.id=o.id AND r.account_id=l.account_id)
           AND (o.kind NOT IN ('friend_invitation_received','friend_request_authorized','presence_updated')
             OR EXISTS(SELECT FROM friendships WHERE pid_low=least(p.pid,o.source_pid) AND pid_high=greatest(p.pid,o.source_pid)))
           AND (o.kind<>'presence_updated' OR NOT EXISTS(SELECT FROM penne_muted_presence WHERE recipient_pid=p.pid AND source_pid=o.source_pid))
         ORDER BY o.created_at,o.id LIMIT 64")
            .bind(&self.penne_id).bind(&self.device_subject).fetch_all(&self.db).await?;
        self.pending.retain(|d| {
            due.iter()
                .any(|e| e.id == d.id && e.account_id == d.account_id)
        });
        for d in due {
            if self
                .pending
                .iter()
                .any(|e| e.id == d.id && e.account_id == d.account_id)
            {
                continue;
            }
            let mut payload = d.payload.clone();
            payload["type"] = json!(d.kind);
            payload["id"] = json!(d.id);
            payload["createdAt"] = json!(d.created);
            if let Some(uid) = &d.source {
                payload["friendId"] = json!(uid);
            }
            if let Some(frame) = wire::notification(
                Utc::now().timestamp() as u64,
                &d.kind,
                &payload,
                &d.account_id,
            ) {
                let receipt = Some(Action::Written(
                    d.recipient_pid,
                    d.id.clone(),
                    d.account_id.clone(),
                ));
                if self.outgoing.try_send(Outbound { frame, receipt }).is_err() {
                    break;
                }
                self.pending.push_back(d);
            }
        }
        Ok(())
    }

    async fn apply(&mut self, action: Action) -> sqlx::Result<()> {
        match action {
            Action::Presence(p) => {
                self.publish(p).await?;
            }
            Action::Synced => {
                self.dispatch_due().await?;
            }
            Action::Subscribe(topic) => {
                if topic.len() <= 256 && !topic.contains('\0') {
                    sqlx::query("INSERT INTO penne_subscriptions(penne_id,topic) VALUES($1,$2) ON CONFLICT DO NOTHING").bind(&self.penne_id).bind(topic).execute(&self.db).await?;
                }
            }
            Action::Ack(_) | Action::Written(..) => {
                if let Some(i) = self.pending.iter().position(|d| match &action {
                    Action::Written(pid, id, account) => {
                        d.recipient_pid == *pid && d.id == *id && d.account_id == *account
                    }
                    Action::Ack(id) => d.id == *id,
                    _ => false,
                }) {
                    let d = &self.pending[i];
                    sqlx::query("INSERT INTO penne_receipts(recipient_pid,id,account_id)
                    SELECT recipient_pid,id,$3 FROM penne_outbox WHERE recipient_pid=$1 AND id=$2 ON CONFLICT DO NOTHING")
                    .bind(d.recipient_pid).bind(&d.id).bind(&d.account_id).execute(&self.db).await?;
                    self.pending.remove(i);
                }
            }
            Action::Resend(id) => {
                self.pending.retain(|d| d.id != id && d.kind != id);
                self.dispatch_due().await?;
            }
            Action::Power(sleep) if self.asleep != sleep => {
                self.asleep = sleep;
                if sleep {
                    self.close_presence().await;
                    self.active_users.clear();
                } else {
                    for update in self.last_presence.clone().into_values() {
                        self.publish(update).await?;
                    }
                    self.dispatch_due().await?;
                }
            }
            Action::Power(_) => {}
        }
        Ok(())
    }

    async fn run(mut self, mut input: mpsc::Receiver<Action>) {
        self.console
            .penne_hub
            .attach(self.session_id, self.penne_id.clone(), &self.outgoing);
        let mut events = self.console.presence_events.subscribe();
        let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(30));
        let mut poll = tokio::time::interval(std::time::Duration::from_secs(3));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_retry = tokio::time::Instant::now();
        loop {
            tokio::select! {
                _=self.outgoing.closed()=>break,
                next=input.recv()=>{
                    let Some(action)=next else{break};
                    if let Err(e)=self.apply(action).await{eprintln!("Penne action failed: {e}");}
                }
                event=events.recv()=>match event{
                    Ok(event)=>self.receive_event(event).await,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>{
                        for (recipient,user) in &self.active_users{self.send_presence_snapshot(recipient,user).await;}
                    }
                    Err(_)=>break,
                },
                _=poll.tick()=>{
                    if last_retry.elapsed().as_secs()>=30{self.pending.clear();last_retry=tokio::time::Instant::now();}
                    if let Err(e)=self.dispatch_due().await{eprintln!("Penne delivery failed: {e}");}
                }
                _=heartbeat.tick()=>{
                    match ticket(&self.db,&self.ticket_hash,None).await {
                        Ok(Ticket::Valid(..))=>{},
                        Ok(Ticket::Invalid|Ticket::Forbidden)=>{eprintln!("penne-fro worker session={} reason=ticket_invalid",self.session_id);break},
                        Err(_)=>{eprintln!("penne-fro worker session={} reason=ticket_lookup_failed",self.session_id);break},
                    }
                    if !self.asleep{self.refresh_presence().await;}
                }
            }
        }
        self.console.penne_hub.detach(self.session_id);
        self.close_presence().await;
    }
}

#[derive(Debug, PartialEq)]
enum Ticket {
    Valid(String, String),
    Invalid,
    Forbidden,
}

async fn ticket(db: &PgPool, hash: &[u8], client_device_id: Option<&str>) -> sqlx::Result<Ticket> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT t.penne_id,t.device_subject,
            CASE WHEN t.expires_at<=now() THEN 'expired'
                 WHEN r.penne_id IS NULL THEN 'missing_registration'
                 WHEN r.revoked_at IS NOT NULL THEN 'revoked'
                 WHEN r.device_subject<>t.device_subject THEN 'device_mismatch'
                 WHEN t.client_device_id<>$2 THEN 'client_device_mismatch'
                 WHEN EXISTS(SELECT FROM account_bans WHERE pid=p.pid) THEN 'banned'
                 WHEN EXISTS(SELECT FROM accounts WHERE pid=p.pid AND disabled) THEN 'disabled'
                 ELSE 'valid' END
         FROM penne_tickets t
         LEFT JOIN penne_registrations r USING(penne_id)
         LEFT JOIN console_profiles p ON p.baas_user_id=t.baas_user_id
         WHERE t.ticket_hash=$1",
    )
    .bind(hash)
    .bind(client_device_id)
    .fetch_optional(db)
    .await?;
    match row {
        Some((id, subject, reason)) if reason == "valid" => Ok(Ticket::Valid(id, subject)),
        invalid => {
            let reason = invalid
                .as_ref()
                .map_or("unknown_ticket", |(_, _, reason)| reason.as_str());
            eprintln!("penne-fro rejected ticket reason={reason}");
            Ok(match reason {
                "banned" | "disabled" => Ticket::Forbidden,
                _ => Ticket::Invalid,
            })
        }
    }
}

struct Frontline {
    payload: web::Payload,
    buffer: web::BytesMut,
    controls: mpsc::Sender<Action>,
    deliveries: mpsc::Receiver<Outbound>,
    session_id: Uuid,
    started: std::time::Instant,
    rx: u64,
    tx: u64,
    reason: &'static str,
    reconcile: bool,
    eof: bool,
    opened: bool,
}

fn frame_name(kind: u8) -> &'static str {
    match kind {
        4 => "PutRecord",
        5 => "DeleteRecord",
        6 => "RootHash",
        7 => "LeafHash",
        8 => "SyncComplete",
        9 => "Ack",
        12 => "HandoverResult",
        14 => "PowerState",
        16 => "Ping",
        17 => "Pong",
        20 => "Idle",
        23 => "SubscribeTopic",
        26 => "ResendRequest",
        27 => "DAPresence",
        28 => "SubscriptionListRequest",
        32 => "Hi",
        _ => "Unknown",
    }
}

impl Drop for Frontline {
    fn drop(&mut self) {
        eprintln!(
            "penne-fro close session={} reason={} elapsed_ms={} rx={} tx={} uplink_eof={} buffered={}",
            self.session_id,
            self.reason,
            self.started.elapsed().as_millis(),
            self.rx,
            self.tx,
            self.eof,
            self.buffer.len()
        );
    }
}

impl Frontline {
    fn new(
        payload: web::Payload,
        controls: mpsc::Sender<Action>,
        deliveries: mpsc::Receiver<Outbound>,
        session_id: Uuid,
        reconcile: bool,
    ) -> Self {
        Self {
            payload,
            buffer: web::BytesMut::new(),
            controls,
            deliveries,
            session_id,
            reconcile,
            started: std::time::Instant::now(),
            rx: 0,
            tx: 0,
            reason: "response_dropped",
            eof: false,
            opened: false,
        }
    }

    fn stop(&mut self, reason: &'static str) -> Option<Vec<u8>> {
        self.reason = reason;
        None
    }

    fn enqueue(&mut self, action: Action) -> Option<()> {
        match self.controls.try_send(action) {
            Ok(()) => Some(()),
            Err(err) => {
                self.reason = match err {
                    mpsc::error::TrySendError::Full(_) => "control_queue_full",
                    mpsc::error::TrySendError::Closed(_) => "worker_closed",
                };
                None
            }
        }
    }

    async fn next(&mut self) -> Option<Vec<u8>> {
        if !self.opened {
            self.opened = true;
            return Some(wire::hello());
        }
        loop {
            if self.buffer.len() >= 4 {
                let size = u32::from_le_bytes(self.buffer[..4].try_into().ok()?) as usize;
                if size > wire::MAX_FRAME {
                    return self.stop("oversize_frame");
                }
                if self.buffer.len() >= size + 4 {
                    let bytes = self.buffer.split_to(size + 4);
                    let Some(msg) = wire::Message::parse(&bytes[4..]) else {
                        return self.stop("invalid_envelope");
                    };
                    let kind = msg.kind().unwrap_or_default();
                    self.rx += 1;
                    let reply = msg.dispatch(Utc::now().timestamp() as u64, self.reconcile);
                    let status = match &reply {
                        Some(r) => match &r.action {
                            Some(Action::Power(true)) => "sleep",
                            Some(Action::Power(false)) => "awake",
                            _ => "handled",
                        },
                        None if kind == 7 && !self.reconcile => "reconciliation_off",
                        None if matches!(kind, 20 | 28 | 32) => "no_reply",
                        None => "ignored",
                    };
                    eprintln!(
                        "penne-fro rx session={} type={}({kind}) bytes={} status={status}",
                        self.session_id,
                        frame_name(kind),
                        bytes.len()
                    );
                    let Some(reply) = reply else { continue };
                    if let Some(action) = reply.action {
                        self.enqueue(action)?;
                    }
                    if reply.frame.is_some() {
                        return reply.frame;
                    }
                    continue;
                }
            }
            tokio::select! {
                biased;
                chunk=self.payload.next(),if !self.eof=>match chunk{
                    Some(Ok(bytes))=>self.buffer.extend_from_slice(&bytes),
                    Some(Err(_))=>return self.stop("payload_error"),
                    None if !self.buffer.is_empty()=>return self.stop("truncated_frame"),
                    None=>{
                        self.eof=true;
                        eprintln!("penne-fro uplink_eof session={} rx={} elapsed_ms={}",self.session_id,self.rx,self.started.elapsed().as_millis());
                    }
                },
                next=self.deliveries.recv()=>{
                    let Some(outgoing)=next else {return self.stop("worker_closed")};
                    if let Some(receipt)=outgoing.receipt{self.enqueue(receipt)?;}
                    return Some(outgoing.frame)
                },
            }
        }
    }
}

fn frontline_ticket(value: &str) -> Option<&str> {
    let value = value.trim();
    let token = super::bearer_value(value).unwrap_or(value);
    (!token.is_empty()
        && !token.contains(char::is_whitespace)
        && !token.eq_ignore_ascii_case("bearer"))
    .then_some(token)
}

pub(crate) async fn fro_stream(
    request: HttpRequest,
    payload: web::Payload,
    state: web::Data<State>,
    console: web::Data<ConsoleState>,
) -> HttpResponse {
    let hostname = host(&request);
    let advertised = super::frontline();
    let headers = request.headers();
    eprintln!(
        "penne-fro ingress http={:?} method={} host={:?} advertised={:?} forwarded_host_present={} authorization_present={}",
        request.version(), request.method(), hostname, advertised,
        headers.contains_key("x-forwarded-host") || headers.contains_key("forwarded"),
        headers.contains_key("authorization"),
    );
    if request.method() != Method::POST
        || !(hostname == advertised
            || (hostname.starts_with("fro-")
                && (hostname.ends_with(".hac.lp1.penne.srv.nintendo.net")
                    || hostname.ends_with(".hac.lp1.penne.srv.mystiko.ink"))))
    {
        eprintln!("penne-fro rejected status=404 reason=unexpected_host_or_method host={hostname:?}");
        return HttpResponse::NotFound().finish();
    }
    super::log_diagnostics(&request);
    let Some(token) = request
        .headers()
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(frontline_ticket)
        .filter(|v| !v.is_empty())
    else {
        eprintln!("penne-fro rejected ticket reason=missing_or_malformed_authorization");
        return HttpResponse::Unauthorized().json(json!({"status":401,"errorCode":"credentials_required","title":"Credentials required","detail":"The frontline connection requires a login ticket","type":"https://penne.nintendo.net/errors/1.0.0/401/credentials_required"}));
    };
    let ticket_hash = token_hash(token);
    let (penne_id,device_subject)=match ticket(&state.db,&ticket_hash,super::client_device_id(&request)).await{
        Ok(Ticket::Valid(id,subject))=>(id,subject),
        Ok(Ticket::Forbidden)=>return HttpResponse::Forbidden().json(json!({
            "status":403,"errorCode":"forbidden","title":"Forbidden",
            "detail":"This account cannot use the Mystiko network",
            "type":"https://penne.nintendo.net/errors/1.0.0/403/forbidden"
        })),
        Ok(Ticket::Invalid)=>return HttpResponse::Unauthorized().json(json!({"status":401,"errorCode":"invalid_credentials","title":"Invalid credentials","detail":"The login ticket is not usable","type":"https://penne.nintendo.net/errors/1.0.0/401/invalid_credentials"})),
        Err(e)=>{eprintln!("Penne ticket lookup failed: {e}");return HttpResponse::ServiceUnavailable().finish()}
    };
    let asleep = request
        .headers()
        .get("X-Power-State")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "sleep" | "asleep"));
    let duplex = request
        .headers()
        .get("transfer-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.eq_ignore_ascii_case("chunked"));
    let (controls, input) = mpsc::channel(256);
    let (outgoing, deliveries) = mpsc::channel(64);
    let session = FroSession {
        db: state.db.clone(),
        console,
        penne_id,
        device_subject,
        ticket_hash,
        session_id: Uuid::new_v4(),
        active_users: HashMap::new(),
        last_presence: HashMap::new(),
        asleep,
        outgoing,
        pending: VecDeque::new(),
    };
    let session_id = session.session_id;
    let reconcile = std::env::var_os("NX_PENNE_RECONCILE").is_some_and(|v| !v.is_empty());
    eprintln!(
        "penne-fro open session={session_id} http={:?} chunked={duplex} asleep={asleep} reconcile={reconcile}",
        request.version()
    );
    actix_web::rt::spawn(session.run(input));
    let stream = Frontline::new(payload, controls, deliveries, session_id, reconcile);
    HttpResponse::Ok()
        .insert_header(("X-Accel-Buffering", "no"))
        .content_type("application/octet-stream")
        .streaming(futures_util::stream::unfold(stream, |mut s| async move {
            let frame = s.next().await?;
            s.tx += 1;
            let kind = wire::Message::parse(&frame[4..])
                .and_then(|m| m.kind())
                .unwrap_or_default();
            eprintln!(
                "penne-fro tx session={} type={}({kind}) bytes={}",
                s.session_id,
                frame_name(kind),
                frame.len()
            );
            Some((Ok::<_, std::io::Error>(web::Bytes::from(frame)), s))
        }))
}
