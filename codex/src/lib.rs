//! Exact Fovea ADV registration groups. The device service only inspects them.
//! Only the foreground desktop application can commit a confirmed change.
#![cfg(target_os = "macos")]
use fovea_adv_core::agent::{HOOKS, HOOK_LIMIT};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{self, ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;
mod editor;
pub use editor::{Change, Plan};
#[derive(Copy, Clone, Eq, PartialEq, Default, Debug)]
pub enum Link {
    #[default]
    Off,
    Legacy,
    Native,
    Invalid,
}

impl Link {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Native => "native",
            Self::Legacy => "legacy",
            Self::Invalid => "invalid",
        }
    }
    pub fn enabled(self) -> bool {
        matches!(self, Self::Legacy | Self::Native)
    }
    pub fn diagnostics(self) -> Value {
        json!({"installed":self.enabled(),"error":self==Self::Invalid,"native":self==Self::Native,"excerpts":false})
    }
}

fn quote(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    if !path.is_absolute() || s.chars().any(char::is_control) {
        return None;
    }
    Some(format!("'{}'", s.replace('\'', "'\"'\"'")))
}
fn group(command: String) -> Value {
    json!({"hooks":[{"type":"command","command":command,"timeout":2,"async":true}]})
}
pub struct Registry {
    path: PathBuf,
    legacy: PathBuf,
    program: PathBuf,
}
impl Registry {
    pub fn local(home: &Path, program: PathBuf) -> Self {
        let codex = std::env::var_os("CODEX_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"));
        Self::new(home, &codex, program)
    }
    pub fn context(&self) -> String {
        // A different service executable or CODEX_HOME cannot edit this registration.
        let mut hash = Sha256::new();
        for path in [&self.program, &self.path, &self.legacy] {
            hash.update(path.as_os_str().as_encoded_bytes());
            hash.update([0]);
        }
        format!("{:x}", hash.finalize())
    }
    pub fn new(home: &Path, codex: &Path, program: PathBuf) -> Self {
        Self {
            path: codex.join("hooks.json"),
            legacy: home.join("Library/Application Support/com.fovea.adv/codex.py"),
            program,
        }
    }
    fn native(&self) -> Option<Value> {
        Some(group(format!("{} --codex-hook", quote(&self.program)?)))
    }
    pub fn template(&self) -> Option<Value> {
        let entry = self.native()?;
        let mut result = json!({"hooks":{}});
        for name in HOOKS {
            result["hooks"][name] = json!([entry]);
        }
        Some(result)
    }
    fn legacy_group(&self) -> io::Result<Value> {
        Ok(group(format!(
            "/usr/bin/python3 -I {}",
            quote(&self.legacy).ok_or(ErrorKind::InvalidInput)?
        )))
    }
    fn contents(&self, path: &Path) -> io::Result<Zeroizing<Vec<u8>>> {
        if !path.is_absolute() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)?;
        let m = f.metadata()?;
        if !m.is_file()
            || m.uid() != unsafe { libc::geteuid() }
            || m.nlink() != 1
            || m.mode() & 0o022 != 0
            || m.len() > HOOK_LIMIT as u64
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut raw = Zeroizing::new(Vec::new());
        f.take(HOOK_LIMIT as u64 + 1).read_to_end(&mut raw)?;
        if raw.len() > HOOK_LIMIT {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(raw)
    }
    fn classify(&self, raw: &[u8]) -> io::Result<Link> {
        let config: Value = serde_json::from_slice(raw)?;
        if !config.is_object() {
            return Err(ErrorKind::InvalidData.into());
        }
        let Some(hooks) = config.get("hooks") else {
            return Ok(Link::Off);
        };
        if !hooks.is_object()
            || HOOKS
                .iter()
                .any(|k| hooks.get(*k).is_some_and(|v| !v.is_array()))
        {
            return Err(ErrorKind::InvalidData.into());
        }
        let native = self.native().ok_or(ErrorKind::InvalidInput)?;
        let legacy = self.legacy_group()?;
        for key in HOOKS {
            for entry in hooks[key].as_array().into_iter().flatten() {
                if entry == &native || entry == &legacy {
                    continue;
                }
                if entry["hooks"].as_array().into_iter().flatten().any(|cmd| {
                    cmd["command"].as_str().is_some_and(|s| {
                        s.contains("--codex-hook") || s.contains("com.fovea.adv/codex.py")
                    })
                }) {
                    return Ok(Link::Invalid);
                }
            }
        }
        let count = |target: &Value| {
            HOOKS.map(|key| {
                hooks[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|entry| *entry == target)
                    .count()
            })
        };
        match (count(&native), count(&legacy)) {
            ([1, 1, 1, 1, 1, 1], [0, 0, 0, 0, 0, 0]) => Ok(Link::Native),
            ([0, 0, 0, 0, 0, 0], [1, 1, 1, 1, 1, 1]) => {
                let m = self
                    .legacy
                    .symlink_metadata()
                    .map_err(|_| ErrorKind::InvalidData)?;
                Ok(
                    if m.is_file() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o022 == 0
                    {
                        Link::Legacy
                    } else {
                        Link::Invalid
                    },
                )
            }
            ([0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0]) => Ok(Link::Off),
            _ => Ok(Link::Invalid),
        }
    }
    pub fn inspect(&self) -> Link {
        match self
            .contents(&self.path)
            .and_then(|raw| self.classify(&raw))
        {
            Ok(link) => link,
            Err(e) if e.kind() == ErrorKind::NotFound => Link::Off,
            Err(_) => Link::Invalid,
        }
    }
}
