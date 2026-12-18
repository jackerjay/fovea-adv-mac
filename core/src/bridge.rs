//! Explicit set, never toggle. A request cannot be replayed across authentications.
use serde_json::Value;
pub const PROTOCOL: &str = "V1";
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Request {
    pub generation: u64,
    pub enable: bool,
}
impl Request {
    pub fn parse(line: &str) -> Option<Self> {
        let (gen, mode) = line.strip_prefix("bridge1:")?.split_once(':')?;
        let generation = gen.parse().ok()?;
        let enable = match mode {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let req = Self { generation, enable };
        (req.line() == line && generation != 0).then_some(req)
    }
    pub fn line(self) -> String {
        format!(
            "bridge1:{}:{}",
            self.generation,
            if self.enable { "on" } else { "off" }
        )
    }
    pub fn allowed(self, s: &Value) -> bool {
        let v = &s["voice"];
        self.generation != 0
            && s["generation"] == self.generation
            && s["phase"] == "online"
            && s["verified"] == true
            && s["binding"] == "local"
            && !crate::install::active(s)
            && s["desk"]["recording"] == 0
            && matches!(s["desk"]["sync"].as_str(), Some("ready" | "saved"))
            && v["protocol"] == PROTOCOL
            && v["enabled"] == !self.enable
            && s["voiceReady"] == !self.enable
            && if self.enable {
                v["audio"] == "ready"
                    && v["capacity"] == true
                    && matches!(v["stage"].as_str(), Some("idle" | "paused"))
            } else {
                v["stage"] == "ready"
            }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn capability_and_generation_required_for_each_direction() {
        let mut state = json!({"phase":"online","binding":"local","verified":true,"generation":4,"voiceReady":false,
         "voice":{"protocol":"V1","enabled":false,"capacity":true,"stage":"idle","audio":"ready"},
         "desk":{"recording":0,"sync":"ready"}});
        let on = Request::parse("bridge1:4:on").unwrap();
        let off = Request::parse("bridge1:4:off").unwrap();
        assert!(on.allowed(&state) && !off.allowed(&state));
        for bad in [
            "bridge1:0:on",
            "bridge1:04:off",
            "bridge1:4:toggle",
            "bridge1:4:off:on",
        ] {
            assert!(Request::parse(bad).is_none());
        }
        for (path, value) in [
            ("/voice/audio", json!("missingDriver")),
            ("/voice/capacity", json!(false)),
            ("/voice/protocol", Value::Null),
            ("/verified", json!(false)),
            ("/desk/recording", json!(1)),
            ("/desk/sync", json!("saving")),
            ("/generation", json!(5)),
        ] {
            let mut copy = state.clone();
            *copy.pointer_mut(path).unwrap() = value;
            assert!(!on.allowed(&copy));
        }
        state["voice"]["enabled"] = true.into();
        state["voiceReady"] = true.into();
        state["voice"]["stage"] = "ready".into();
        assert!(off.allowed(&state) && !on.allowed(&state));
        for stage in ["speaking", "draining", "pausing"] {
            state["voice"]["stage"] = stage.into();
            assert!(!off.allowed(&state));
        }
        state["voice"]["stage"] = "ready".into();
        state["update"] = json!({"stage":"restart"});
        assert!(!off.allowed(&state));
    }
}
