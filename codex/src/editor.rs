//! Foreground-only editing. A plan is single-use and bound to the exact file
//! shown at confirmation. No RPC to edit a path or supply an executable.
use super::*;
use serde_json::value::RawValue;
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs::{self, DirBuilder, File, Permissions},
    io::Write,
    ops::Range,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, PermissionsExt},
    },
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    Install,
    Migrate,
    Remove,
}
type Bytes = Zeroizing<Vec<u8>>;
pub struct Plan {
    registry: Registry,
    before: Option<Bytes>,
    after: Bytes,
    parent: (u64, u64),
    target: Link,
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}
fn need(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}

// Retain raw member slices so writing six arrays never reserializes a user's
// other hooks. Reject duplicate fields, including escaped key spellings.
fn members(mut input: &str) -> io::Result<BTreeMap<String, &str>> {
    input = input
        .trim()
        .strip_prefix('{')
        .ok_or_else(invalid)?
        .trim_start();
    let mut fields = BTreeMap::new();
    while !input.starts_with('}') {
        let mut names = serde_json::Deserializer::from_str(input).into_iter::<String>();
        let key = names.next().ok_or_else(invalid)??;
        input = input[names.byte_offset()..]
            .trim_start()
            .strip_prefix(':')
            .ok_or_else(invalid)?
            .trim_start();
        let mut values = serde_json::Deserializer::from_str(input).into_iter::<&RawValue>();
        let value = values.next().ok_or_else(invalid)??.get();
        need(fields.insert(key, value).is_none())?;
        input = input[values.byte_offset()..].trim_start();
        if let Some(rest) = input.strip_prefix(',') {
            input = rest.trim_start()
        }
    }
    Ok(fields)
}
fn span(whole: &str, part: &str) -> Range<usize> {
    let start = part.as_ptr() as usize - whole.as_ptr() as usize;
    start..start + part.len()
}
fn edit(registry: &Registry, raw: &str, prior: Link, op: Change) -> io::Result<Bytes> {
    let root = members(raw)?;
    let native = registry.native().ok_or_else(invalid)?;
    let target = if prior == Link::Legacy {
        registry.legacy_group()?
    } else {
        native.clone()
    };
    let add = native.to_string();
    let mut edits = vec![];
    if let Some(hooks) = root.get("hooks") {
        let arrays = members(hooks)?;
        let mut extra = vec![];
        for name in HOOKS {
            let Some(array) = arrays.get(name) else {
                need(op == Change::Install)?;
                extra.push(format!("\"{name}\":[{add}]"));
                continue;
            };
            let parts: Vec<&RawValue> = serde_json::from_str(array)?;
            if op == Change::Install {
                let end = span(raw, array).end - 1;
                let separator = if parts.is_empty() { "" } else { "," };
                edits.push((end..end, format!("{separator}{add}")));
                continue;
            }
            let idx = parts
                .iter()
                .position(|r| serde_json::from_str::<Value>(r.get()).ok().as_ref() == Some(&target))
                .ok_or_else(invalid)?;
            let item = parts[idx].get();
            let group = members(item)?;
            let commands: Vec<&RawValue> =
                serde_json::from_str(group.get("hooks").ok_or_else(invalid)?)?;
            need(commands.len() == 1)?;
            members(commands[0].get())?;
            let mut range = span(raw, item);
            if op == Change::Remove {
                if idx > 0 {
                    range.start = span(raw, parts[idx - 1].get()).end
                } else if parts.len() > 1 {
                    range.end = span(raw, parts[1].get()).start
                }
                edits.push((range, String::new()))
            } else {
                edits.push((range, add.clone()))
            }
        }
        if !extra.is_empty() {
            let end = span(raw, hooks).end - 1;
            let sep = if arrays.is_empty() { "" } else { "," };
            edits.push((end..end, format!("{sep}{}", extra.join(","))));
        }
    } else {
        need(op == Change::Install)?;
        let value = registry.template().ok_or_else(invalid)?;
        let end = raw.trim_end().len() - 1;
        let sep = if root.is_empty() { "" } else { "," };
        edits.push((end..end, format!("{sep}\"hooks\":{}", value["hooks"])));
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut next = Zeroizing::new(Vec::new());
    let mut pos = 0;
    for (range, replacement) in edits {
        need(range.start >= pos)?;
        next.extend_from_slice(&raw.as_bytes()[pos..range.start]);
        next.extend_from_slice(replacement.as_bytes());
        pos = range.end;
    }
    next.extend_from_slice(&raw.as_bytes()[pos..]);
    need(next.len() <= HOOK_LIMIT)?;
    Ok(next)
}

fn directory(path: &Path) -> io::Result<(u64, u64)> {
    let m = path.symlink_metadata()?;
    need(m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o022 == 0)?;
    Ok((m.dev(), m.ino()))
}
fn rename(a: &Path, b: &Path, flags: u32) -> io::Result<()> {
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| invalid());
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: NUL-terminated paths are borrowed for the duration of the syscall.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

impl Registry {
    fn optional(&self) -> io::Result<Option<Bytes>> {
        match self.contents(&self.path) {
            Ok(raw) => Ok(Some(raw)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub fn prepare(self, expected: &str, op: Change) -> io::Result<Plan> {
        let parent = directory(self.path.parent().ok_or_else(invalid)?)?;
        let before = self.optional()?;
        let raw = before.as_deref().map(Vec::as_slice).unwrap_or(b"{}\n");
        let previous = self.classify(raw)?;
        need(previous.label() == expected)?;
        let target = match (previous, op) {
            (Link::Off, Change::Install) | (Link::Legacy, Change::Migrate) => Link::Native,
            (Link::Native | Link::Legacy, Change::Remove) => Link::Off,
            _ => return Err(invalid()),
        };
        let after = edit(
            &self,
            std::str::from_utf8(raw).map_err(|_| invalid())?,
            previous,
            op,
        )?;
        need(self.classify(&after)? == target)?;
        Ok(Plan {
            registry: self,
            before,
            after,
            parent,
            target,
        })
    }
}

impl Plan {
    pub fn path(&self) -> &Path {
        &self.registry.path
    }
    pub fn commit(self) -> io::Result<()> {
        let dir = self.path().parent().ok_or_else(invalid)?;
        need(directory(dir)? == self.parent && self.registry.optional()? == self.before)?;
        let backups = dir.join(".fovea-adv-backups");
        if !backups.try_exists()? {
            DirBuilder::new().mode(0o700).create(&backups)?
        }
        directory(&backups)?;
        need(backups.symlink_metadata()?.mode() & 0o777 == 0o700)?;
        let name = format!(
            "hooks-{:016x}.backup",
            getrandom::u64().map_err(|_| invalid())?
        );
        let temp = backups.join(name);
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        let mut stage = || -> io::Result<()> {
            file.write_all(&self.after)?;
            file.sync_all()?;
            need(directory(dir)? == self.parent && self.registry.optional()? == self.before)?;
            rename(
                &temp,
                self.path(),
                if self.before.is_some() {
                    libc::RENAME_SWAP
                } else {
                    libc::RENAME_EXCL
                },
            )
        };
        if let Err(e) = stage() {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if let Some(before) = &self.before {
            // The atomic exchange keeps even an intervening writer's original.
            // On a race only exchange back if our own output is still in place.
            if self.registry.contents(&temp).ok().as_ref() != Some(before) {
                if self.registry.contents(self.path()).ok().as_ref() == Some(&self.after) {
                    rename(&temp, self.path(), libc::RENAME_SWAP)?;
                    fs::remove_file(&temp)?;
                }
                return Err(invalid());
            }
            fs::set_permissions(&temp, Permissions::from_mode(0o600))?;
        }
        File::open(dir)?.sync_all()?;
        need(
            self.registry.contents(self.path())? == self.after
                && self.registry.inspect() == self.target,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("Fovea's 测试-{:x}", getrandom::u64().unwrap()));
            DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }
        fn reg(&self) -> Registry {
            Registry::new(
                &self.0,
                &self.0,
                self.0
                    .join("Fovea ADV Preview.app/Contents/MacOS/FoveaService"),
            )
        }
        fn backup(&self) -> PathBuf {
            self.0.join(".fovea-adv-backups")
        }
        fn write(&self, data: impl AsRef<[u8]>) {
            fs::write(self.reg().path, data).unwrap()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn preserves_unrelated_bytes_backs_up_and_rechecks() {
        let t = Temp::new();
        let other =
            r#"{ "matcher" : "中文", "hooks" : [ {"type":"command", "command": "unrelated"} ] }"#;
        let raw=format!("{{\n\t\"hooks\": {{\"Stop\": [ {other} ],\"Keep\":[{other}] }},\n\t\"notes\" : \"\\\\n\" }}\n");
        t.write(&raw);
        let plan = t.reg().prepare("off", Change::Install).unwrap();
        assert!(!t.backup().exists());
        assert_eq!(fs::read_to_string(plan.path()).unwrap(), raw);
        plan.commit().unwrap();
        assert_eq!(t.reg().inspect(), Link::Native);
        let backups = fs::read_dir(t.backup())
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), raw);
        let changed = fs::read_to_string(t.reg().path).unwrap();
        assert_eq!(changed.matches(other).count(), 2);
        assert!(changed.contains("\t\"notes\" : \"\\\\n\""));
        assert_eq!(changed.matches("--codex-hook").count(), 6);
        assert!(t.reg().prepare("off", Change::Install).is_err());
        let p = t.reg().prepare("native", Change::Remove).unwrap();
        t.write(format!("{changed}\n"));
        assert!(p.commit().is_err());
        assert_eq!(
            fs::read_to_string(t.reg().path).unwrap(),
            format!("{changed}\n")
        );
        t.reg()
            .prepare("native", Change::Remove)
            .unwrap()
            .commit()
            .unwrap();
        let removed = fs::read_to_string(t.reg().path).unwrap();
        assert_eq!(removed.matches(other).count(), 2);
        assert!(!removed.contains("--codex-hook"));
        assert_eq!(t.reg().inspect(), Link::Off);
    }
    #[test]
    fn first_use_and_concurrent_creator() {
        let t = Temp::new();
        let first = t.reg().prepare("off", Change::Install).unwrap();
        let stale = t.reg().prepare("off", Change::Install).unwrap();
        first.commit().unwrap();
        assert!(stale.commit().is_err());
        assert_eq!(t.reg().inspect(), Link::Native);
        assert_eq!(t.reg().path.metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(t.backup()).unwrap().count(), 0);
        assert_eq!(t.reg().context(), t.reg().context());
        assert_ne!(
            t.reg().context(),
            Registry::new(&t.0, &t.0, t.0.join("other")).context()
        );
    }
    #[test]
    fn migrate_only_exact_legacy_groups() {
        let t = Temp::new();
        let script = t.reg().legacy;
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        fs::write(&script, b"test fixture").unwrap();
        let mut cfg = json!({"hooks":{}});
        for key in HOOKS {
            cfg["hooks"][key] = json!([t.reg().legacy_group().unwrap(),{"hooks":[{"type":"command","command":"existing"}]}]);
        }
        t.write(cfg.to_string());
        assert_eq!(t.reg().inspect(), Link::Legacy);
        assert!(t.reg().prepare("legacy", Change::Install).is_err());
        t.reg()
            .prepare("legacy", Change::Migrate)
            .unwrap()
            .commit()
            .unwrap();
        assert_eq!(t.reg().inspect(), Link::Native);
        assert_eq!(fs::read_to_string(&script).unwrap(), "test fixture");
        t.reg()
            .prepare("native", Change::Remove)
            .unwrap()
            .commit()
            .unwrap();
        let read = fs::read_to_string(t.reg().path).unwrap();
        assert_eq!(read.matches("existing").count(), 6);
        assert!(!read.contains("--codex-hook") && !read.contains("codex.py"));
    }
    #[test]
    fn reject_unsafe_conflicting_or_duplicate_entries() {
        use std::os::unix::fs::symlink;
        let t = Temp::new();
        for raw in [
            r#"{"hooks":{"Stop":1}}"#,
            r#"{"hooks":{},"h\u006foks":{}}"#,
            r#"{"hooks":{"Stop":[],"Stop":[]}}"#,
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"another --codex-hook"}]}]}}"#,
            r#"["bad"]"#,
            "invalid",
        ] {
            t.write(raw);
            assert!(t.reg().prepare("off", Change::Install).is_err());
            assert_eq!(fs::read_to_string(t.reg().path).unwrap(), raw)
        }
        t.write("{}");
        let other = t.0.join("unrelated");
        fs::hard_link(t.reg().path, &other).unwrap();
        assert!(t.reg().prepare("off", Change::Install).is_err());
        fs::remove_file(t.reg().path).unwrap();
        symlink(&other, t.reg().path).unwrap();
        assert!(t.reg().prepare("off", Change::Install).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "{}");
        assert!(!t.backup().exists());
    }
}
