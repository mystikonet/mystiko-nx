use serde_json::Value;

#[derive(Clone, Debug)]
pub(crate) struct PresenceUpdate {
    pub(crate) device_account_id: String,
    pub(crate) user_id: String,
    pub(crate) state: String,
    pub(crate) extras: Value,
}

pub(crate) struct Message<'a> {
    data: &'a [u8],
    root: usize,
}

impl<'a> Message<'a> {
    pub(crate) fn parse(data: &'a [u8]) -> Option<Self> {
        let root = read_u32(data, 0)? as usize;
        table_field(data, root, 0)?;
        Some(Self { data, root })
    }

    pub(crate) fn kind(&self) -> Option<u8> {
        self.data
            .get(table_field(self.data, self.root, 0)?)
            .copied()
    }
}

fn read_u16(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(pos..pos.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(pos..pos.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn follow(data: &[u8], pos: usize) -> Option<usize> {
    pos.checked_add(read_u32(data, pos)? as usize)
        .filter(|next| *next < data.len())
}

fn table_field(data: &[u8], table: usize, index: usize) -> Option<usize> {
    let distance = read_u32(data, table)? as i32;
    let vtable = table.checked_add_signed(-(distance as isize))?;
    let length = read_u16(data, vtable)? as usize;
    let entry = vtable.checked_add(4 + index.checked_mul(2)?)?;
    if entry.checked_add(2)? > vtable.checked_add(length)? {
        return None;
    }
    let offset = read_u16(data, entry)? as usize;
    (offset != 0).then(|| table.checked_add(offset)).flatten()
}

fn read_string(data: &[u8], field: usize) -> Option<String> {
    let pos = follow(data, field)?;
    let length = read_u32(data, pos)? as usize;
    let start = pos.checked_add(4)?;
    let end = start.checked_add(length)?;
    Some(std::str::from_utf8(data.get(start..end)?).ok()?.to_owned())
}

struct Builder {
    data: Vec<u8>,
}

impl Builder {
    fn new() -> Self {
        Self { data: vec![0; 8] }
    }

    fn align(&mut self, alignment: usize, remainder: usize) {
        while self.data.len() % alignment != remainder {
            self.data.push(0);
        }
    }

    fn table(&mut self, object_size: u16, fields: &[u16], root_time: bool) -> usize {
        self.align(2, 0);
        let vtable = self.data.len();
        self.data
            .extend_from_slice(&(4 + fields.len() as u16 * 2).to_le_bytes());
        self.data.extend_from_slice(&object_size.to_le_bytes());
        for field in fields {
            self.data.extend_from_slice(&field.to_le_bytes());
        }
        if root_time {
            self.align(8, 4);
        } else {
            self.align(4, 0);
        }
        let table = self.data.len();
        self.data.resize(table + object_size as usize, 0);
        self.put_u32(table, (table - vtable) as u32);
        table
    }

    fn put_u32(&mut self, pos: usize, value: u32) {
        self.data[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u64(&mut self, pos: usize, value: u64) {
        self.data[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn point(&mut self, field: usize, target: usize) {
        self.put_u32(field, (target - field) as u32);
    }

    fn string(&mut self, value: &str) -> usize {
        self.align(4, 0);
        let pos = self.data.len();
        self.data
            .extend_from_slice(&(value.len() as u32).to_le_bytes());
        self.data.extend_from_slice(value.as_bytes());
        self.data.push(0);
        pos
    }

    fn vector(&mut self, value: &[u8]) -> usize {
        self.align(4, 0);
        let pos = self.data.len();
        self.data
            .extend_from_slice(&(value.len() as u32).to_le_bytes());
        self.data.extend_from_slice(value);
        pos
    }

    fn finish(mut self, root: usize) -> Vec<u8> {
        self.put_u32(0, root as u32);
        self.align(8, 0);
        let mut output = Vec::with_capacity(self.data.len() + 4);
        output.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        output.extend_from_slice(&self.data);
        output
    }
}

pub const MAX_FRAME: usize = 1 << 20;
pub const TTL: u64 = 3600;

#[derive(Debug)]
pub enum Action {
    Presence(PresenceUpdate),
    Power(bool),
    Subscribe(String),
    Ack(String),
    Written(i64, String, String),
    Resend(String),
    Synced,
}

#[derive(Default)]
pub struct Reply {
    pub frame: Option<Vec<u8>>,
    pub action: Option<Action>,
}

impl Message<'_> {
    fn field(&self, table: usize, i: usize) -> Option<usize> {
        table_field(self.data, table, i)
    }
    fn child(&self, table: usize, i: usize) -> Option<usize> {
        follow(self.data, self.field(table, i)?)
    }
    fn string(&self, table: usize, i: usize) -> Option<String> {
        read_string(self.data, self.field(table, i)?)
    }
    fn first_entry(&self, body: usize) -> Option<usize> {
        let vector = self.child(body, 0)?;
        if read_u32(self.data, vector)? == 0 {
            return None;
        }
        self.child(follow(self.data, vector + 4)?, 1)
    }
    fn u64(&self, table: usize, i: usize) -> Option<u64> {
        let pos = self.field(table, i)?;
        Some(u64::from_le_bytes(
            self.data.get(pos..pos + 8)?.try_into().ok()?,
        ))
    }

    pub fn dispatch(&self, now: u64) -> Option<Reply> {
        let mut reply = Reply::default();
        let kind = self.kind()?;
        if kind == 8 {
            reply.action = Some(Action::Synced);
            return Some(reply);
        }
        let body = self.child(self.root, 1)?;
        match kind {
            4 | 5 => {
                let name = self.string(self.first_entry(body)?, 0)?;
                if !name.is_empty() {
                    reply.frame = Some(ack(&name));
                }
            }
            6 => {
                let count = self
                    .field(self.root, 2)
                    .and_then(|p| read_u32(self.data, p))
                    .unwrap_or_default();
                reply.frame = Some(sync(None, count, now));
            }
            7 => reply.frame = Some(sync(Some(&self.string(body, 0)?), 0, now)),
            9 => reply.action = Some(Action::Ack(self.string(body, 0)?)),
            14 => {
                let state = self
                    .field(body, 0)
                    .and_then(|p| read_u16(self.data, p))
                    .unwrap_or_default();
                if state <= 1 {
                    reply.action = Some(Action::Power(state == 1));
                }
            }
            16 => reply.frame = Some(pong(self.u64(body, 0).unwrap_or_default())),
            23 => {
                let topic = [3, 2, 1]
                    .into_iter()
                    .filter_map(|i| self.string(body, i))
                    .find(|s| !s.is_empty())?;
                reply.frame = Some(ack("topic.subscription"));
                reply.action = Some(Action::Subscribe(topic.to_ascii_lowercase()));
            }
            26 => reply.action = Some(Action::Resend(self.string(body, 0)?)),
            27 => {
                let device_account_id = self.string(body, 0)?;
                let user_id = self.string(body, 1)?;
                if user_id.is_empty() || device_account_id.is_empty() {
                    return None;
                }
                reply.frame = Some(ack(&format!("{user_id}/{device_account_id}")));
                if let Some(detail) = self.child(body, 2) {
                    let state = match self
                        .field(detail, 0)
                        .and_then(|i| self.data.get(i))
                        .copied()
                        .unwrap_or_default()
                    {
                        0 => "OFFLINE",
                        2 => "ONLINE",
                        3 => "PLAYING",
                        _ => "INACTIVE",
                    };
                    let extras = self
                        .string(detail, 1)
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .filter(Value::is_object)
                        .unwrap_or_else(|| serde_json::json!({}));
                    reply.action = Some(Action::Presence(PresenceUpdate {
                        device_account_id,
                        user_id,
                        state: state.into(),
                        extras,
                    }));
                }
            }
            _ => return None,
        }
        Some(reply)
    }
}

fn control(kind: u8) -> (Builder, usize) {
    let mut b = Builder::new();
    let root = b.table(12, &[7, 8], false);
    b.data[root + 7] = kind;
    (b, root)
}
pub fn hello() -> Vec<u8> {
    let (mut b, root) = control(12);
    let body = b.table(8, &[4], false);
    b.point(root + 8, body);
    b.finish(root)
}
fn ack(name: &str) -> Vec<u8> {
    let (mut b, root) = control(9);
    let body = b.table(8, &[4], false);
    b.point(root + 8, body);
    let text = b.string(name);
    b.point(body + 4, text);
    b.finish(root)
}
fn pong(echo: u64) -> Vec<u8> {
    let (mut b, root) = control(17);
    let body = b.table(12, &[4], true);
    b.point(root + 8, body);
    b.put_u64(body + 4, echo);
    b.finish(root)
}
fn timed(kind: u8, now: u64) -> (Builder, usize) {
    let mut b = Builder::new();
    let root = b.table(32, &[7, 8, 12, 16, 24], false);
    debug_assert_eq!(root % 8, 0);
    b.data[root + 7] = kind;
    b.put_u64(root + 16, now);
    b.put_u64(root + 24, now + TTL);
    (b, root)
}
fn sync(namespace: Option<&str>, count: u32, now: u64) -> Vec<u8> {
    let (mut b, root) = timed(if namespace.is_some() { 7 } else { 6 }, now);
    b.put_u32(root + 12, count);
    let body = if let Some(ns) = namespace {
        let body = b.table(12, &[4, 8], false);
        let name = b.string(ns);
        b.point(body + 4, name);
        body
    } else {
        b.table(8, &[4], false)
    };
    b.point(root + 8, body);
    let empty = b.vector(&[]);
    b.point(body + if namespace.is_some() { 8 } else { 4 }, empty);
    b.finish(root)
}

pub fn notification(now: u64, kind: &str, event: &Value, account_id: &str) -> Option<Vec<u8>> {
    let receiver =
        std::env::var("MYSTIKO_PENNE_RECEIVER").unwrap_or_else(|_| "0x010000000000000e".into());
    message(now, kind, &event.to_string(), account_id, &receiver)
}
pub fn message(
    now: u64,
    kind: &str,
    json: &str,
    account_id: &str,
    receiver: &str,
) -> Option<Vec<u8>> {
    if receiver.len() > 4095 || kind.len() > 47 || json.len() > 4095 {
        return None;
    }
    let (mut b, root) = timed(4, now);
    let tag = b.string("NX");
    b.point(root + 12, tag);
    let body = b.table(12, &[4, 8], false);
    b.point(root + 8, body);
    b.data[body + 8] = 1;
    let list = b.vector(&[0; 4]);
    b.put_u32(list, 1);
    b.point(body + 4, list);
    let entry = b.table(12, &[7, 8], false);
    b.data[entry + 7] = 1;
    b.point(list + 4, entry);
    let msg = b.table(20, &[4, 8, 12, 0, 16], false);
    b.point(entry + 8, msg);
    b.data[msg + 8] = 1;
    let name = b.string(kind);
    b.point(msg + 4, name);
    let data = b.string(json);
    b.point(msg + 16, data);
    let meta = b.table(16, &[0, 4, 8, 0, 12], false);
    b.point(msg + 12, meta);
    for (offset, s) in [(4, receiver), (8, account_id), (12, "")] {
        let ptr = b.string(s);
        b.point(meta + offset, ptr);
    }
    Some(b.finish(root))
}
