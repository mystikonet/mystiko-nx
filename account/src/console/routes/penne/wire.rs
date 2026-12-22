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
        read_u32(data, root)?;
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

fn vtable(data: &[u8], table: usize) -> Option<(usize, usize)> {
    let distance = read_u32(data, table)? as i32;
    let vtable = table.checked_add_signed(-(distance as isize))?;
    let length = read_u16(data, vtable)? as usize;
    let end = vtable.checked_add(length)?;
    (length >= 4 && end <= data.len()).then_some((vtable, end))
}

fn table_field(data: &[u8], table: usize, index: usize) -> Option<usize> {
    let (vtable, end) = vtable(data, table)?;
    let entry = vtable.checked_add(4 + index.checked_mul(2)?)?;
    if entry.checked_add(2)? > end {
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

#[derive(Default)]
struct Builder {
    data: Vec<u8>,
    alignment: usize,
}

enum Field {
    Skip,
    Byte(u8),
    Short(u16),
    Word(u32),
    Long(u64),
    Offset(usize),
}
use Field::*;

impl Builder {
    fn prep(&mut self, width: usize, extra: usize) {
        self.alignment = self.alignment.max(width);
        let len = self.data.len() + extra;
        self.data.resize(len.next_multiple_of(width) - extra, 0);
    }

    fn push<const N: usize>(&mut self, bytes: [u8; N]) {
        self.data.extend(bytes.into_iter().rev());
    }

    fn reference(&mut self, target: usize) {
        self.push(((self.data.len() + 4 - target) as u32).to_le_bytes());
    }

    fn string(&mut self, text: &str) -> usize {
        self.prep(4, text.len() + 1);
        self.data.push(0);
        self.data.extend(text.bytes().rev());
        self.push((text.len() as u32).to_le_bytes());
        self.data.len()
    }

    fn vector(&mut self, items: &[usize]) -> usize {
        self.prep(4, 0);
        for &item in items.iter().rev() {
            self.reference(item);
        }
        self.push((items.len() as u32).to_le_bytes());
        self.data.len()
    }

    fn table<const N: usize>(&mut self, fields: [Field; N]) -> usize {
        let mut offsets = [0; N];
        let mut low = None;
        for (i, field) in fields.into_iter().enumerate().rev() {
            let width = match field {
                Skip => continue,
                Byte(_) => 1,
                Short(_) => 2,
                Word(_) | Offset(_) => 4,
                Long(_) => 8,
            };
            self.prep(width, 0);
            low.get_or_insert(self.data.len());
            match field {
                Skip => unreachable!(),
                Byte(v) => self.data.push(v),
                Short(v) => self.push(v.to_le_bytes()),
                Word(v) => self.push(v.to_le_bytes()),
                Long(v) => self.push(v.to_le_bytes()),
                Offset(v) => self.reference(v),
            }
            offsets[i] = self.data.len();
        }
        debug_assert_ne!(offsets[N - 1], 0);
        let vlen = 4 + 2 * N;
        self.prep(4, 0);
        self.push((vlen as u32).to_le_bytes());
        let start = self.data.len();
        for offset in offsets.into_iter().rev() {
            let relative = if offset == 0 { 0 } else { start - offset };
            self.push((relative as u16).to_le_bytes());
        }
        self.push(((start - low.unwrap()) as u16).to_le_bytes());
        self.push((vlen as u16).to_le_bytes());
        start
    }

    fn finish(mut self, root: usize) -> Vec<u8> {
        self.prep(self.alignment, 4);
        self.reference(root);
        self.push((self.data.len() as u32).to_le_bytes());
        self.data.reverse();
        self.data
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

    pub fn dispatch(&self, now: u64, reconcile: bool) -> Option<Reply> {
        let mut reply = Reply::default();
        let kind = self.kind()?;
        if kind == 8 {
            reply.action = Some(Action::Synced);
            return Some(reply);
        }
        if kind == 16 {
            let echo = self
                .child(self.root, 1)
                .and_then(|body| self.u64(body, 0))
                .unwrap_or_default();
            reply.frame = Some(pong(echo));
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
            7 if reconcile => reply.frame = Some(sync(Some(&self.string(body, 0)?), 0, now)),
            9 => reply.action = Some(Action::Ack(self.string(body, 0)?)),
            14 => {
                vtable(self.data, body)?;
                let state = self
                    .field(body, 0)
                    .and_then(|p| read_u16(self.data, p))
                    .unwrap_or_default();
                if state > 1 {
                    return None;
                }
                reply.frame = Some(ack(if state == 1 { "Sleep" } else { "Awake" }));
                reply.action = Some(Action::Power(state == 1));
            }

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

fn control(kind: u8, payload: impl FnOnce(&mut Builder) -> Field) -> Vec<u8> {
    let mut b = Builder::default();
    let value = payload(&mut b);
    let body = b.table([value]);
    let root = b.table([Byte(kind), Offset(body)]);
    b.finish(root)
}
pub fn hello() -> Vec<u8> {
    control(12, |_| Byte(0))
}
fn ack(name: &str) -> Vec<u8> {
    control(9, |b| Offset(b.string(name)))
}
fn pong(echo: u64) -> Vec<u8> {
    control(17, |_| Long(echo))
}
fn timed(mut b: Builder, kind: u8, body: usize, tag: Field, now: u64) -> Vec<u8> {
    let root = b.table([Byte(kind), Offset(body), tag, Long(now), Long(now + TTL)]);
    b.finish(root)
}
fn sync(namespace: Option<&str>, count: u32, now: u64) -> Vec<u8> {
    let mut b = Builder::default();
    let empty = b.vector(&[]);
    let (kind, body) = if let Some(ns) = namespace {
        let name = b.string(ns);
        (7, b.table([Offset(name), Offset(empty)]))
    } else {
        (6, b.table([Offset(empty)]))
    };
    timed(b, kind, body, Word(count), now)
}

pub fn notification(now: u64, kind: &str, event: &Value, account_id: &str) -> Option<Vec<u8>> {
    let receiver = ["MYSTIKO_PENNE_RECEIVER", "NX_PENNE_RECEIVER"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_else(|| "0x010000000000000e".into());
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
    let mut b = Builder::default();
    let receiver = b.string(receiver);
    let account = b.string(account_id);
    let tag = b.string("");
    let meta = b.table([Skip, Offset(receiver), Offset(account), Skip, Offset(tag)]);
    let name = b.string(kind);
    let data = b.string(json);
    let msg = b.table([Offset(name), Short(1), Offset(meta), Skip, Offset(data)]);
    let entry = b.table([Byte(1), Offset(msg)]);
    let list = b.vector(&[entry]);
    let body = b.table([Offset(list), Byte(1)]);
    let tag = b.string("NX");
    Some(timed(b, 4, body, Offset(tag), now))
}
