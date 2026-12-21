//! Codex status only. Neither hook payloads nor user text are part of an Event.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

pub const PROTOCOL: &str = "A1";
pub const HOOK_LIMIT: usize = 1024 * 1024;
pub const HOOKS: [&str; 6] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "Interrupt",
    "Stop",
];
const TOOLS: [&str; 8] = [
    "Shell", "Read", "Edit", "Search", "Web", "Agent", "Tool", "",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    state: u8,
    task: u32,
    tool: &'static str,
}

// One active Codex session is one task. Never transmit the session string,
// a prompt or a path. Unkeyed legacy events cannot be counted.
fn task_key(item: &Value) -> u32 {
    for field in ["session_id", "thread_id", "turn_id"] {
        if let Some(id) = item[field]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 256)
        {
            let digest = Sha256::new()
                .chain_update(b"fovea/agent/v1/")
                .chain_update(id)
                .finalize();
            return u32::from_le_bytes(digest[..4].try_into().unwrap()).max(1);
        }
    }
    0
}
fn message_task(value: &Value) -> Option<u32> {
    match value.get("task") {
        None => Some(0),
        Some(id) => u32::try_from(id.as_u64()?).ok().filter(|n| *n != 0),
    }
}

fn category(name: &str) -> &'static str {
    if name.is_empty() {
        return "";
    }
    let name = name.to_ascii_lowercase();
    for (k, terms) in [
        ("Shell", &["bash", "shell", "exec_command"][..]),
        ("Read", &["read", "view"]),
        ("Edit", &["edit", "patch", "write_file"]),
        ("Search", &["search", "grep"]),
        ("Web", &["browser", "web"]),
        ("Agent", &["agent"]),
    ] {
        if terms.iter().any(|term| name.contains(term)) {
            return k;
        }
    }
    "Tool"
}

impl Event {
    pub fn hook(payload: &[u8]) -> Option<Self> {
        if payload.len() > HOOK_LIMIT {
            return None;
        }
        let item: Value = serde_json::from_slice(payload).ok()?;
        let result = &item["tool_response"];
        let state = match item["hook_event_name"].as_str()? {
            "UserPromptSubmit" | "PreToolUse" => 1,
            "PermissionRequest" => 2,
            "Interrupt" => 3,
            "Stop" => 4,
            "PostToolUse"
                if result["success"] == false
                    || result["is_error"] == true
                    || result["isError"] == true =>
            {
                5
            }
            "PostToolUse" => 1,
            _ => return None,
        };
        Some(Self {
            state,
            task: task_key(&item),
            tool: category(item["tool_name"].as_str().unwrap_or("")),
        })
    }
    pub fn from_message(value: &Value) -> Option<Self> {
        if value["source"] != 1 {
            return None;
        }
        let state = value["state"].as_u64()?;
        if !(1..=5).contains(&state) {
            return None;
        }
        let name = value["tool"].as_str()?;
        let tool = TOOLS.into_iter().find(|t| *t == name)?;
        Some(Self {
            state: state as u8,
            task: message_task(value)?,
            tool,
        })
    }
    fn message(self) -> Value {
        let mut row = json!({"source":1,"state":self.state,"tool":self.tool});
        if self.task != 0 {
            row["task"] = self.task.into();
        }
        row
    }
    pub fn line(self) -> String {
        format!("event:{}\n", self.message())
    }
    pub fn complete(self) -> bool {
        self.state == 4
    }
}
// Text is allowed only on a separate opt-in path. A firmware message has
// 83 bytes for the UTF-8 body. Do not split a code point at either boundary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Excerpt([u8; 83], u32);
impl std::fmt::Debug for Excerpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Excerpt(redacted)")
    }
}
impl Excerpt {
    pub fn new(raw: &str) -> Option<Self> {
        let mut text = String::new();
        for word in raw.split_whitespace() {
            if !text.is_empty() {
                text.push(' ')
            }
            text.extend(word.chars().take(128));
            if text.len() > 128 {
                break;
            }
        }
        if text.chars().any(|c| c.is_control() || matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){return None}
        let lower = text.to_lowercase();
        if [
            "password",
            "secret",
            "bearer",
            "token",
            "api key",
            "api_key",
            "api-key",
            "apikey",
            "sk-",
            "/users/",
            "/home/",
            "http:",
            "https:",
            "www.",
            "@",
            "密码",
            "密钥",
            "口令",
            "验证码",
            "-----begin",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            return None;
        }
        let bytes = text
            .chars()
            .take(64)
            .map(char::len_utf8)
            .sum::<usize>()
            .min(83);
        let content = text[..text.floor_char_boundary(bytes)].trim();
        if content.is_empty() {
            return None;
        }
        let mut data = [0u8; 83];
        data[..content.len()].copy_from_slice(content.as_bytes());
        Some(Self(data, 0))
    }
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap().trim_end_matches('\0')
    }
    pub fn from_hook(raw: &[u8]) -> Option<Self> {
        if raw.len() > HOOK_LIMIT {
            return None;
        }
        let data: Value = serde_json::from_slice(raw).ok()?;
        if data["hook_event_name"] != "Stop" {
            return None;
        }
        let mut item = Self::new(data["last_assistant_message"].as_str()?)?;
        item.1 = task_key(&data);
        Some(item)
    }
    pub fn message(&self) -> Value {
        if self.1 == 0 {
            json!(self.text())
        } else {
            json!({"task":self.1,"text":self.text()})
        }
    }
    pub fn from_message(value: &Value) -> Option<Self> {
        if let Some(s) = value.as_str() {
            return Self::new(s);
        }
        let mut item = Self::new(value["text"].as_str()?)?;
        item.1 = message_task(value)?;
        Some(item)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Update {
    Clear,
    Activity(Event),
    Final(Excerpt),
}
impl Update {
    pub fn task(self) -> u32 {
        match self {
            Self::Clear => 0,
            Self::Activity(e) => e.task,
            Self::Final(e) => e.1,
        }
    }
    pub fn supersedes(self, previous: Self) -> bool {
        if self.task() == 0 {
            return previous.task() == 0 && !matches!(previous, Self::Clear);
        }
        matches!((self,previous),(Self::Activity(a),Self::Activity(b)) if a==b && a.state==1)
    }
    // INFO bit 17 only. Preserve opcode 3 for older boards and clears.
    pub fn packet(self, seconds: u32, limit: usize, keyed: bool) -> Vec<u8> {
        let limit = limit.min(90);
        if !keyed || self.task() == 0 {
            return self.limited(seconds, limit);
        }
        let mut bytes = self.limited(seconds, limit.saturating_sub(4));
        bytes[0] = 6;
        bytes.splice(7..7, self.task().to_le_bytes());
        bytes
    }
    pub fn payload(self, seconds: u32) -> Vec<u8> {
        self.limited(seconds, 90)
    }
    pub fn limited(self, seconds: u32, limit: usize) -> Vec<u8> {
        let mut buf = vec![3];
        buf.extend_from_slice(&seconds.to_le_bytes());
        match self {
            Self::Clear => buf.extend_from_slice(&[0, 0]),
            Self::Activity(e) => {
                buf.extend_from_slice(&[1, e.state]);
                buf.extend_from_slice(e.tool.as_bytes());
            }
            Self::Final(excerpt) => {
                buf.extend_from_slice(&[1, 4]);
                let text = excerpt.text();
                buf.extend_from_slice(
                    &text.as_bytes()
                        [..text.floor_char_boundary(limit.saturating_sub(7).min(text.len()))],
                );
            }
        }
        buf
    }
}

#[derive(Default)]
pub struct Feed(VecDeque<(Event, f64, Option<Excerpt>)>);
impl Feed {
    pub fn update(&mut self, event: Update, at: f64) {
        let (event, excerpt) = match event {
            Update::Activity(e) => (e, None),
            Update::Final(item) => (
                Event {
                    state: 4,
                    tool: "",
                    task: item.1,
                },
                Some(item),
            ),
            Update::Clear => {
                self.0.clear();
                return;
            }
        };
        if event.state == 1 && self.0.front().is_some_and(|(last, _, _)| last == &event) {
            self.0.pop_front();
        }
        self.0.push_front((event, at, excerpt));
        if self.0.len() > 12 {
            // Discard old history before the last known state of an active task.
            let drop_at = self
                .0
                .iter()
                .enumerate()
                .rfind(|(index, (e, _, _))| {
                    e.task == 0
                        || !matches!(e.state, 1 | 2)
                        || self.0.iter().take(*index).any(|(v, _, _)| v.task == e.task)
                })
                .map_or(12, |(i, _)| i);
            self.0.remove(drop_at.max(1));
        }
    }
    pub fn rows(&self) -> Value {
        self.0
            .iter()
            .map(|(event, at, _)| {
                let mut row = event.message();
                row["at"] = (*at).into();
                row
            })
            .collect()
    }
    pub fn excerpts(&self) -> Value {
        self.0
            .iter()
            .map(|(_, _, e)| json!(e.as_ref().map(Excerpt::text)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excerpts_require_final_reply_and_never_enter_status() {
        for input in [
            "https://example.org",
            "password=ABC",
            "SECRET",
            "user@example.org",
            "my api_key",
            "密钥",
            "前\u{202e}后",
            "   ",
        ] {
            assert!(Excerpt::new(input).is_none());
        }
        let mut raw = json!({"hook_event_name":"PreToolUse","last_assistant_message":"机密","prompt":"private"});
        assert!(Excerpt::from_hook(raw.to_string().as_bytes()).is_none());
        raw["hook_event_name"] = "Stop".into();
        let item = Excerpt::from_hook(raw.to_string().as_bytes()).unwrap();
        let mut feed = Feed::default();
        feed.update(Update::Final(item), 1.);
        assert_eq!(feed.excerpts()[0], "机密");
        assert!(!feed.rows().to_string().contains("机密"));
        assert_eq!(Excerpt::new(&"a".repeat(120)).unwrap().text().len(), 64);
        let long = Update::Final(Excerpt::new(&"语音".repeat(70)).unwrap());
        for limit in 7..=90 {
            let wire = long.limited(3, limit);
            assert!(wire.len() <= limit && std::str::from_utf8(&wire[7..]).is_ok())
        }
        feed.update(Update::Clear, 2.);
        assert_eq!(feed.excerpts(), json!([]));
    }
    #[test]
    fn task_roundtrip_and_legacy_fallback() {
        let raw = |id: &str, tool: &str| {
            json!({"session_id":id,"hook_event_name":"PreToolUse","tool_name":tool}).to_string()
        };
        let event =
            |id: &str, tool: &str| Update::Activity(Event::hook(raw(id, tool).as_bytes()).unwrap());
        let a = event("private-a", "read");
        let b = event("private-b", "edit");
        assert_ne!(a.task(), b.task());
        assert_eq!(a.task(), event("private-a", "edit").task());
        assert_eq!(a.packet(25, 90, false), a.payload(25));
        assert_eq!(event("", "read").packet(25, 90, true)[0], 3);
        let bytes = a.packet(25, 90, true);
        assert_eq!(&bytes[..7], &[6, 25, 0, 0, 0, 1, 1]);
        assert_eq!(&bytes[7..11], &a.task().to_le_bytes());
        assert_eq!(&bytes[11..], b"Read");
        let mut f = Feed::default();
        f.update(b, 1.);
        for i in 0..50 {
            f.update(
                event("private-a", if i % 2 == 0 { "read" } else { "edit" }),
                i as f64,
            );
        }
        assert_eq!(f.rows()[11]["task"], b.task());
        assert!(!f.rows().to_string().contains("private"));
        let e=Excerpt::from_hook(json!({"hook_event_name":"Stop","session_id":"private-a","last_assistant_message":"一二三四五六"}).to_string().as_bytes()).unwrap();
        let stop = Update::Final(Excerpt::from_message(&e.message()).unwrap());
        assert_eq!(stop.task(), a.task());
        for limit in 11..=90 {
            let wire = stop.packet(2, limit, true);
            assert!(wire.len() <= limit && std::str::from_utf8(&wire[11..]).is_ok());
        }
        for bad in [json!(0), json!("secret"), json!(-1), json!(4294967296u64)] {
            assert!(
                Event::from_message(&json!({"source":1,"state":1,"task":bad,"tool":"Edit"}))
                    .is_none()
            );
        }
    }
    #[test]
    fn status_and_category_only() {
        for (name, state) in HOOKS.iter().zip([1, 1, 2, 1, 3, 4]) {
            let j = json!({"hook_event_name":name,"tool_name":"functions.exec_command","last_assistant_message":"private","tool_input":{"args":"private"},"prompt":"private","session_id":"private"});
            let event = Event::hook(j.to_string().as_bytes()).unwrap();
            assert_eq!(
                event,
                Event {
                    state,
                    task: task_key(&j),
                    tool: "Shell"
                }
            );
            let msg = event.line();
            assert!(!msg.contains("private"));
            assert_eq!(
                Event::from_message(&serde_json::from_str(&msg[6..]).unwrap()),
                Some(event)
            );
            assert_eq!(
                Update::Activity(event).payload(123),
                [&[3, 123, 0, 0, 0, 1, state][..], b"Shell"].concat()
            );
        }
        for (name, tool) in [
            ("ReadFile", "Read"),
            ("apply_patch", "Edit"),
            ("grep", "Search"),
            ("browser", "Web"),
            ("spawn_agent", "Agent"),
            ("private", "Tool"),
            ("", ""),
        ] {
            assert_eq!(category(name), tool);
        }
        for result in [
            json!({"isError":true}),
            json!({"is_error":true}),
            json!({"success":false}),
        ] {
            let j = json!({"hook_event_name":"PostToolUse","tool_response":result});
            assert_eq!(Event::hook(j.to_string().as_bytes()).unwrap().state, 5);
        }
        assert_eq!(Update::Clear.payload(123), [3, 123, 0, 0, 0, 0, 0]);
    }
    #[test]
    fn no_arbitrary_sources_or_tools() {
        assert!(Event::hook(&vec![0; HOOK_LIMIT + 1]).is_none());
        assert!(Event::hook(br#"{"hook_event_name":"unknown"}"#).is_none());
        for (k, v) in [
            ("state", json!(0)),
            ("state", json!(6)),
            ("state", json!(true)),
            ("tool", json!("/private/path")),
            ("source", json!(2)),
            ("source", json!(true)),
        ] {
            let mut e = json!({"source":1,"state":1,"tool":"Edit"});
            e[k] = v;
            assert_eq!(Event::from_message(&e), None)
        }
    }
    #[test]
    fn coalesces_running_bounds_and_clears() {
        let mut feed = Feed::default();
        for t in 0..100 {
            feed.update(
                Update::Activity(Event {
                    state: 1,
                    task: 0,
                    tool: "Read",
                }),
                t as f64,
            )
        }
        assert_eq!(
            feed.rows(),
            json!([{"at":99.0,"source":1,"state":1,"tool":"Read"}])
        );
        for t in 0..20 {
            feed.update(
                Update::Activity(Event {
                    state: 2,
                    tool: "",
                    task: 0,
                }),
                t as f64,
            )
        }
        assert_eq!(feed.rows().as_array().unwrap().len(), 12);
        assert_eq!(feed.rows()[11]["at"], 8.0);
        feed.update(Update::Clear, 20.);
        assert_eq!(feed.rows(), json!([]))
    }
}
