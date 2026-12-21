//! Read-only discovery of an explicitly configured Codex adapter. No hook editor,
//! shell, or user-provided executable in the device service.
use crate::telemetry::wall;
use fovea_adv_core::agent::{Event, Excerpt, Feed, Update, HOOK_LIMIT, PROTOCOL};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};
use zeroize::Zeroizing;

pub use fovea_adv_codex::{Link, Registry};

// Stop and the running device service must both be the registered executable.
// Ordinary status-only events remain compatible with the old Python adapter.
pub fn same_program(stream: &UnixStream) -> bool {
    std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .is_ok_and(|path| crate::service_peer::peer_matches(stream, &path))
}

// Stdin always stays local. An unavailable receiver must never change a tool's
// approval or result, so the caller silently returns success even on failure.
pub fn forward(cache: &Path, reader: impl Read) -> io::Result<()> {
    let mut bytes = Zeroizing::new(Vec::new());
    reader.take(HOOK_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    let Some(event) = Event::hook(&bytes) else {
        return Ok(());
    };
    let mut stream = crate::service_peer::private_socket(cache, "observer.sock")?;
    let timeout = Some(Duration::from_millis(180));
    stream.set_write_timeout(timeout)?;
    stream.set_read_timeout(timeout)?;
    let message = if event.complete() && same_program(&stream) {
        use std::io::BufRead;
        let mut line = Vec::new();
        let _ = io::BufReader::new((&stream).take(65536)).read_until(b'\n', &mut line);
        let home = std::env::home_dir().ok_or(ErrorKind::InvalidInput)?;
        let registry = Registry::local(&home, std::env::current_exe()?);
        final_line(&bytes, &line, &registry)
    } else {
        None
    };
    drop(bytes);
    stream.write_all(message.unwrap_or_else(|| event.line()).as_bytes())?;
    let _ = stream.read(&mut [0u8; 1]);
    Ok(())
}

fn final_line(raw: &[u8], greeting: &[u8], registry: &Registry) -> Option<String> {
    let msg: Value = serde_json::from_slice(greeting).ok()?;
    let a = &msg["agents"];
    if msg["verified"] != true
        || msg["phase"] != "online"
        || msg["binding"] != "local"
        || a["context"] != registry.context()
        || a["excerpts"] != true
        || a["adapter"] != "native"
        || a["protocol"] != PROTOCOL
    {
        return None;
    }
    let scope = a["scope"].as_str()?;
    // Check the actual registration here, outside the device/audio loop.
    // The owner's background file watcher may still report an older link.
    if !valid_scope(scope) || registry.inspect() != Link::Native {
        return None;
    }
    let excerpt = Excerpt::from_hook(raw)?;
    Some(format!("excerpt:{scope}:{}\n", excerpt.message()))
}
pub fn valid_scope(scope: &str) -> bool {
    scope.len() == 16 && scope.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Default)]
pub struct Agents {
    pub context: Option<String>,
    enabled: bool,
    scope: Option<String>,
    revision: u32,
    link: Link,
    feed: Feed,
    generation: Option<u64>,
    pending: VecDeque<Update>,
}
impl Agents {
    pub fn status(&self) -> Value {
        json!({"protocol":PROTOCOL,"adapter":self.link.label(),"context":self.context,"installed":self.link.enabled(),"error":self.link==Link::Invalid,"excerpts":self.enabled,"scope":self.scope,"revision":self.revision,"feed":self.feed.rows()})
    }
    fn reset(&mut self) {
        self.enabled = false;
        self.scope = (self.generation.is_some() && self.link == Link::Native)
            .then(|| getrandom::u64().ok().map(|s| format!("{s:016x}")))
            .flatten();
    }
    pub fn request(&mut self, line: &str) -> Option<(Value, bool)> {
        if self.link != Link::Native || self.generation.is_none() {
            return None;
        }
        let (scope, op) = line.split_once(':')?;
        if self.scope.as_deref() != Some(scope) {
            return None;
        }
        match op {
            "on" if !self.enabled => {
                self.reset();
                self.scope.as_ref()?;
                self.enabled = true;
                Some((json!(true), true))
            }
            "off" if self.enabled => {
                self.reset();
                self.accept(Update::Clear);
                Some((json!(true), true))
            }
            _ if self.enabled
                && op.strip_prefix("read:")?.parse::<u32>().ok()? == self.revision =>
            {
                Some((self.feed.excerpts(), false))
            }
            _ => None,
        }
    }
    pub fn final_event(&mut self, line: &str) -> bool {
        let Some((scope, body)) = line.split_once(':') else {
            return false;
        };
        if !self.enabled || self.scope.as_deref() != Some(scope) {
            return false;
        }
        let Ok(text) = serde_json::from_str::<Value>(body) else {
            return false;
        };
        Excerpt::from_message(&text).is_some_and(|e| self.accept(Update::Final(e)))
    }
    pub fn observe(&mut self, state: &Value) {
        let generation = if state["phase"] == "online"
            && state["verified"] == true
            && state["binding"] == "local"
        {
            state["generation"].as_u64()
        } else {
            None
        };
        if generation != self.generation {
            if self.enabled {
                self.feed.update(Update::Clear, wall());
            }
            self.generation = generation;
            self.pending.clear();
            self.reset();
        }
    }
    pub fn configure(&mut self, link: Link) -> bool {
        if self.link == link {
            return false;
        }
        if self.link.enabled() {
            self.accept(Update::Clear);
        }
        self.link = link;
        self.reset();
        true
    }
    pub fn accept(&mut self, update: Update) -> bool {
        if !self.link.enabled() || matches!(update, Update::Final(_)) && !self.enabled {
            return false;
        }
        if self.enabled && matches!(update, Update::Clear) {
            // Invalidate a Stop that received permission before the user
            // cleared the feed. Fresh events may still use the current opt-in.
            self.reset();
            self.enabled = self.scope.is_some();
        }
        self.feed.update(update, wall());
        self.revision = self.revision.wrapping_add(1);
        if self.generation.is_some() {
            // A busy device needs the latest status. A clear must precede it.
            if matches!(update, Update::Clear) {
                self.pending.clear()
            } else if self
                .pending
                .back()
                .is_some_and(|old| update.supersedes(*old))
            {
                self.pending.pop_back();
            } else if self.pending.len() >= 24 {
                // Never evict the reset that clears the previous session.
                let at = self
                    .pending
                    .iter()
                    .enumerate()
                    .position(|(i, old)| {
                        !matches!(old, Update::Clear)
                            && self
                                .pending
                                .iter()
                                .skip(i + 1)
                                .any(|v| v.task() == old.task())
                    })
                    .unwrap_or(usize::from(matches!(
                        self.pending.front(),
                        Some(Update::Clear)
                    )));
                self.pending.remove(at);
            }
            self.pending.push_back(update);
        }
        true
    }
    pub fn relay(
        &mut self,
        send: impl FnOnce(Update) -> crate::runtime::Result<bool>,
    ) -> crate::runtime::Result<()> {
        if let Some(&update) = self.pending.front() {
            if send(update)? {
                self.pending.pop_front();
            }
        }
        Ok(())
    }
}
