//! One local supervisor owns a service identity across device reconnects.
//! A voice generation changes on reconnect; the service identity changes on process restart.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const PROTOCOL: &str = "S1";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    App,
    Independent,
}
impl Lifetime {
    pub fn label(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Independent => "independent",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "app" => Some(Self::App),
            "independent" => Some(Self::Independent),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub lifetime: Lifetime,
    pub instance: String,
    pub bundle: String,
}
pub fn identifier(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))[..32].to_owned()
}
pub fn valid(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
impl Service {
    pub fn parse(raw: &Value) -> Option<Self> {
        let instance = raw["instance"].as_str()?;
        let bundle = raw["bundle"].as_str()?;
        if raw["protocol"] != PROTOCOL || !valid(instance) || !valid(bundle) {
            return None;
        }
        Some(Self {
            lifetime: Lifetime::parse(raw["lifetime"].as_str()?)?,
            instance: instance.into(),
            bundle: bundle.into(),
        })
    }
    pub fn snapshot(&self) -> Value {
        json!({"protocol":PROTOCOL,"instance":self.instance,"lifetime":self.lifetime.label(),"bundle":self.bundle})
    }
    pub fn user_can_stop(&self, local: &str, started_here: Option<&Self>) -> bool {
        self.bundle == local
            && (self.lifetime == Lifetime::Independent || started_here == Some(self))
    }
    pub fn stop_line(&self) -> String {
        format!("service1:stop:{}", self.instance)
    }
    pub fn accepts(&self, line: &str) -> bool {
        line == self.stop_line()
    }
    // Opaque UI freshness check, never an authorization credential.
    pub fn ticket(&self) -> u64 {
        u64::from_str_radix(&identifier(self.instance.as_bytes())[..12], 16).unwrap() + 1
    }
}
pub fn busy(state: &Value) -> bool {
    crate::install::active(state)
        || state["history"]["pending"] == true
        || state["binding"] == "pending"
        || state["desk"]["recording"].as_u64().is_some_and(|n| n != 0)
        || state["desk"]["sync"] == "saving"
        || matches!(
            state["desk"]["upgrade"]["stage"].as_str(),
            Some("confirm" | "write" | "verify" | "restart")
        )
        || matches!(
            state["voice"]["stage"].as_str(),
            Some("starting" | "speaking" | "draining" | "binding" | "pairing" | "pausing")
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Service {
        Service {
            lifetime: Lifetime::App,
            instance: identifier(b"one"),
            bundle: identifier(b"bundle"),
        }
    }
    #[test]
    fn stop_is_bound_to_process_lifetime_and_installation() {
        let a = sample();
        let b = Service {
            instance: identifier(b"two"),
            ..a.clone()
        };
        assert!(a.user_can_stop(&a.bundle, Some(&a)));
        assert!(!a.user_can_stop(&a.bundle, None));
        assert!(!a.user_can_stop(&a.bundle, Some(&b)));
        assert_ne!(a.ticket(), b.ticket());
        assert!(a.accepts(&a.stop_line()));
        assert!(!a.accepts(&b.stop_line()));
        let independent = Service {
            lifetime: Lifetime::Independent,
            ..a.clone()
        };
        assert!(independent.user_can_stop(&a.bundle, None));
        assert!(!independent.user_can_stop("different", Some(&independent)));
        assert!(!independent.accepts("service1:stop:*"));
    }
    #[test]
    fn only_known_managers_survive_observer_filter() {
        let mut m = sample().snapshot();
        m["arbitrary"] = json!("ignored");
        let snap = |v: Value| {
            crate::observer::snapshot(&json!({"phase":"searching","service":v})).unwrap()
        };
        assert_eq!(snap(m.clone())["service"], sample().snapshot());
        for (k, v) in [
            ("protocol", "S2"),
            ("lifetime", "cli"),
            ("instance", ""),
            ("bundle", "/tmp/path"),
        ] {
            let mut bad = m.clone();
            bad[k] = json!(v);
            assert!(snap(bad).get("service").is_none());
        }
    }
    #[test]
    fn shutdown_protects_ongoing_operations() {
        assert!(!busy(&json!({"phase":"searching"})));
        assert!(!busy(
            &json!({"voice":{"stage":"ready"},"desk":{"sync":"saved","recording":0}})
        ));
        for phase in ["confirm", "write", "verify", "restart"] {
            assert!(busy(&json!({"phase":"offline","update":{"stage":phase}})));
            assert!(busy(&json!({"desk":{"upgrade":{"stage":phase}}})));
        }
        for phase in ["speaking", "draining", "pairing", "starting", "binding"] {
            assert!(busy(&json!({"voice":{"stage":phase}})));
        }
        for s in [
            json!({"history":{"pending":true}}),
            json!({"binding":"pending"}),
            json!({"desk":{"recording":2}}),
            json!({"desk":{"sync":"saving"}}),
        ] {
            assert!(busy(&s));
        }
    }
}
