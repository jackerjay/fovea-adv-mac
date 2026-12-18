//! A prompt belongs to one BLE connection and one physical Fn + P window.
use serde_json::Value;
pub const PROTOCOL: &str = "B1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub generation: u64,
    pub ticket: u32,
    pub cancel: bool,
}
impl Request {
    pub fn line(self) -> String {
        format!(
            "pair1:{}:{}:{}",
            self.generation,
            self.ticket,
            if self.cancel { "stop" } else { "start" }
        )
    }
    pub fn parse(line: &str) -> Option<Self> {
        let (generation, body) = line.strip_prefix("pair1:")?.split_once(':')?;
        let (ticket, verb) = body.split_once(':')?;
        let request = Self {
            generation: generation.parse().ok()?,
            ticket: ticket.parse().ok()?,
            cancel: verb == "stop",
        };
        (request.line() == line && request.generation != 0 && request.ticket != 0)
            .then_some(request)
    }
    pub fn allowed(self, state: &Value) -> bool {
        let v = &state["voice"];
        self.generation != 0
            && self.ticket != 0
            && state["generation"] == self.generation
            && v["pairProtocol"] == PROTOCOL
            && v["pairTicket"] == self.ticket
            && state["phase"] == "online"
            && state["verified"] == false
            && state["voiceReady"] == false
            && !crate::install::active(state)
            && if self.cancel {
                state["binding"] == "pending" && v["stage"] == "pairing"
            } else {
                state["binding"] == "window" && v["stage"] == "idle"
            }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn stale_prompts_cannot_authorize_another_window() {
        let start = Request::parse("pair1:7:23:start").unwrap();
        let stop = Request::parse("pair1:7:23:stop").unwrap();
        let mut state = json!({"phase":"online","generation":7,"verified":false,"voiceReady":false,"binding":"window","voice":{"stage":"idle","pairTicket":23,"pairProtocol":"B1"}});
        assert!(start.allowed(&state) && !stop.allowed(&state));
        for line in [
            "pair1:7:0:start",
            "pair1:0:23:stop",
            "pair1:7:23:toggle",
            "pair1:7:023:start",
            "pair1:7:23:start:stop",
        ] {
            assert!(Request::parse(line).is_none());
        }
        for (path, value) in [
            ("/verified", json!(true)),
            ("/voiceReady", json!(true)),
            ("/generation", json!(8)),
            ("/voice/pairTicket", json!(24)),
            ("/voice/pairProtocol", Value::Null),
            ("/binding", json!("other")),
        ] {
            let mut copy = state.clone();
            *copy.pointer_mut(path).unwrap() = value;
            assert!(!start.allowed(&copy));
        }
        state["binding"] = "pending".into();
        state["voice"]["stage"] = "pairing".into();
        assert!(!start.allowed(&state) && stop.allowed(&state));
        state["update"] = json!({"stage":"restart"});
        assert!(!stop.allowed(&state));
    }
}
