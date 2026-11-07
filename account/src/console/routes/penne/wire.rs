use rand::{TryRng, rngs::SysRng};
use serde_json::Value;

// fuck you nintendo fuck you nintendo fuck you nintendo fuck you nintendo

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

    pub(crate) fn presence(&self) -> Option<PresenceUpdate> {
        if self.kind()? != 27 {
            return None;
        }
        let body = follow(self.data, table_field(self.data, self.root, 1)?)?;
        let device_account_id = read_string(self.data, table_field(self.data, body, 0)?)?;
        let user_id = read_string(self.data, table_field(self.data, body, 1)?)?;
        let detail = follow(self.data, table_field(self.data, body, 2)?)?;
        let state = match read_u16(self.data, table_field(self.data, detail, 0)?)? {
            3 => "PLAYING",
            2 => "ONLINE",
            1 => "INACTIVE",
            _ => return None,
        };
        let extras: Value =
            serde_json::from_str(&read_string(self.data, table_field(self.data, detail, 1)?)?)
                .ok()?;
        Some(PresenceUpdate {
            device_account_id,
            user_id,
            state: state.to_owned(),
            extras,
        })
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
    let distance = read_u32(data, table)? as usize;
    let vtable = table.checked_sub(distance)?;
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

fn server_message(kind: u8, object_size: u16, fields: &[u16], now: u64) -> (Builder, usize) {
    let mut builder = Builder::new();
    let root = builder.table(object_size, fields, true);
    builder.data[root + fields[0] as usize] = kind;
    builder.put_u64(root + fields[3] as usize, now);
    let fro = builder.string("fro");
    builder.point(root + fields[2] as usize, fro);
    (builder, root)
}

pub(crate) fn hello(now: u64) -> Vec<u8> {
    let (mut builder, root) = server_message(12, 28, &[23, 24, 16, 4], now);
    let body = builder.table(4, &[], false);
    builder.point(root + 24, body);
    builder.finish(root)
}

pub(crate) fn channel_ready(now: u64) -> Vec<u8> {
    let (mut builder, root) = server_message(7, 24, &[19, 20, 12, 4], now);
    let body = builder.table(12, &[8, 4], false);
    builder.point(root + 20, body);
    let list = builder.vector(&[0, 0, 0, 0]);
    builder.data[list..list + 4].copy_from_slice(&1_u32.to_le_bytes());
    builder.point(body + 4, list);
    let item = builder.table(12, &[8, 4], false);
    builder.point(list + 4, item);
    let mut bytes = [0_u8; 20];
    let _ = SysRng.try_fill_bytes(&mut bytes);
    let token = builder.vector(&bytes);
    builder.point(item + 4, token);
    let label = builder.string("c-storage.summary");
    builder.point(item + 8, label);
    let name = builder.string("c-storage");
    builder.point(body + 8, name);
    builder.finish(root)
}

pub(crate) fn subscribed(now: u64) -> Vec<u8> {
    let (mut builder, root) = server_message(6, 24, &[19, 20, 12, 4], now);
    let body = builder.table(8, &[4], false);
    builder.point(root + 20, body);
    let empty = builder.vector(&[]);
    builder.point(body + 4, empty);
    builder.finish(root)
}

pub(crate) fn acknowledged(now: u64, user_id: &str, device_id: &str) -> Vec<u8> {
    let (mut builder, root) = server_message(9, 28, &[23, 24, 16, 4], now);
    builder.data.extend_from_slice(&[0, 0]);
    let body = builder.table(8, &[4], false);
    builder.point(root + 24, body);
    let name = builder.string(&format!("{user_id}/{device_id}"));
    builder.point(body + 4, name);
    builder.finish(root)
}

pub(crate) fn heartbeat(now: u64) -> Vec<u8> {
    let (mut builder, root) = server_message(16, 24, &[19, 20, 12, 4], now);
    let body = builder.table(12, &[4], true);
    builder.put_u64(body + 4, now * 1000);
    builder.point(root + 20, body);
    builder.finish(root)
}

pub(crate) fn notification(
    now: u64,
    event_id: &str,
    event: &Value,
    penne_id: &str,
    account_id: &str,
    recipient_id: &str,
) -> Vec<u8> {
    let (mut builder, root) = server_message(4, 32, &[27, 28, 20, 12, 4], now);
    builder.put_u64(root + 4, now + 7200);
    let body = builder.table(8, &[4], false);
    builder.point(root + 28, body);
    let list = builder.vector(&[0; 4]);
    builder.put_u32(list, 1);
    builder.point(body + 4, list);
    let item = builder.table(12, &[7, 8], false);
    builder.data[item + 7] = 1;
    builder.point(list + 4, item);
    let message = builder.table(32, &[28, 26, 20, 0, 16, 0, 12, 4], true);
    builder.data[message + 26] = 1;
    builder.put_u64(message + 4, now + 7200);
    builder.point(item + 8, message);
    let id = builder.string(event_id);
    builder.point(message + 28, id);
    let data = builder.string(&event.to_string());
    builder.point(message + 16, data);
    let empty = builder.string("");
    builder.point(message + 12, empty);
    let destination = builder.table(28, &[24, 20, 16, 12, 8, 4], false);
    builder.point(message + 20, destination);
    for (field, value) in [
        (24, penne_id),
        (20, "nsa.friends,0x010000000000000e,0x040000000000000e"),
        (16, account_id),
        (12, recipient_id),
        (8, ""),
        (4, ""),
    ] {
        let string = builder.string(value);
        builder.point(destination + field, string);
    }
    builder.finish(root)
}
