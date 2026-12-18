//! Private final text store. No audio, clipboard, model or UI APIs.
#![cfg(unix)]
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    fs::{DirBuilder, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

pub const PROTOCOL: &str = "H1";
pub const LOCALES: [&str; 4] = ["zh_CN", "zh_TW", "en_US", "en_GB"];
pub const MAX_TEXT: usize = 65536;
pub fn valid_id(id: &str, n: usize) -> bool {
    id.len() == n
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
pub fn new_id() -> Option<String> {
    getrandom::u64().ok().map(|n| format!("{n:016x}"))
}
pub fn location(home: &Path) -> PathBuf {
    home.join("Library/Application Support/com.fovea.adv.preview.history/Dictation")
}

// Only controls can travel over the observer socket. Body text and search terms
// are never valid arguments here, even for a client running under the same uid.
#[derive(Debug, PartialEq)]
pub enum Action {
    Check,
    Enable(String),
    Off,
    CardOn,
    CardOff,
    Delete(String),
    Clear,
}
pub struct Control {
    pub revision: String,
    pub action: Action,
}
impl Control {
    pub fn parse(line: &str) -> Option<Self> {
        let fields = line.strip_prefix("hist1:")?.split(':').collect::<Vec<_>>();
        let revision = *fields.first()?;
        if !valid_id(revision, 16) {
            return None;
        }
        let action = match fields[1..] {
            ["check"] => Action::Check,
            ["off"] => Action::Off,
            ["cardOn"] => Action::CardOn,
            ["cardOff"] => Action::CardOff,
            ["enable", name] if LOCALES.contains(&name) => Action::Enable(name.into()),
            ["delete", key] if valid_id(key, 32) => Action::Delete(key.into()),
            ["clear"] => Action::Clear,
            _ => return None,
        };
        Some(Self {
            revision: revision.into(),
            action,
        })
    }
    pub fn allowed(&self, status: &Value) -> bool {
        let h = &status["history"];
        h["protocol"] == PROTOCOL
            && (matches!(self.action, Action::Off | Action::CardOff)
                || h["revision"] == self.revision)
            && match &self.action {
                Action::CardOn => {
                    let d = &status["desk"];
                    h["enabled"] == true
                        && matches!(
                            h["card"].as_str(),
                            Some(
                                "off"
                                    | "missing"
                                    | "readOnly"
                                    | "full"
                                    | "changed"
                                    | "failed"
                                    | "busy"
                                    | "interrupted"
                            )
                        )
                        && status["verified"] == true
                        && status["phase"] == "online"
                        && d["wired"] == true
                        && d["cardUsb"] == true
                        && d["wifiBusy"] != true
                        && d["privateScreen"] != true
                        && d["cardProtocol"] == "C1"
                        && d["usbSession"].as_u64().is_some_and(|id| id != 0)
                }
                Action::CardOff => h["card"].is_string(),
                Action::Enable(locale) => {
                    status["verified"] == true
                        && status["phase"] == "online"
                        && h["locales"]
                            .as_array()
                            .is_some_and(|v| v.iter().any(|l| l == locale))
                }
                Action::Clear | Action::Delete(_) => h["count"].as_u64().is_some_and(|n| n > 0),
                _ => true,
            }
    }
}
pub struct Entry<'a> {
    pub id: &'a str,
    pub completed: f64,
    pub duration: u32,
    pub device: &'a str,
    pub mode: u8,
    pub locale: &'a str,
    pub text: &'a str,
}
pub struct Store(Connection);
impl Store {
    pub fn open(home: &Path, write: bool) -> Option<Self> {
        let dir = location(home);
        let uid = unsafe { libc::geteuid() };
        for d in [dir.parent()?, &dir] {
            if write && !d.try_exists().ok()? {
                DirBuilder::new().mode(0o700).create(d).ok()?
            }
            let m = d.symlink_metadata().ok()?;
            if !m.is_dir() || m.uid() != uid || m.mode() & 0o777 != 0o700 {
                return None;
            }
        }
        let path = dir.join("history.sqlite3");
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .create(write)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .ok()?;
        let m = file.metadata().ok()?;
        if !m.is_file() || m.uid() != uid || m.nlink() != 1 || m.mode() & 0o077 != 0 {
            return None;
        }
        let flags = if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let db =
            Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW).ok()?;
        let current = path.symlink_metadata().ok()?;
        if current.ino() != m.ino() || current.dev() != m.dev() {
            return None;
        }
        db.busy_timeout(Duration::from_millis(100)).ok()?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")
            .ok()?;
        if write {
            db.execute_batch("PRAGMA secure_delete=ON;
                CREATE TABLE IF NOT EXISTS entries(id TEXT PRIMARY KEY, completed REAL, duration INTEGER, device TEXT,
                mode INTEGER, locale TEXT, source TEXT, body TEXT);
                CREATE INDEX IF NOT EXISTS latest ON entries(completed DESC);").ok()?;
        }
        Some(Self(db))
    }
    pub fn count(&self) -> Option<u64> {
        self.0
            .query_row(
                "SELECT count(*) FROM entries WHERE source='local'",
                [],
                |row| row.get(0),
            )
            .ok()
    }
    pub fn insert(&mut self, e: Entry<'_>, allowed: impl Fn() -> bool) -> Option<bool> {
        let body = e.text.trim();
        if body.is_empty()
            || body.len() > MAX_TEXT
            || body.contains('\0')
            || !valid_id(e.id, 32)
            || !(1..=300000).contains(&e.duration)
            || !LOCALES.contains(&e.locale)
            || e.mode > 1
            || !e.device.starts_with("DOT-")
            || e.device.len() != 10
            || !e.device[4..].bytes().all(|b| b.is_ascii_hexdigit())
            || !e.completed.is_finite()
            || !allowed()
        {
            return Some(false);
        }
        let tx = self.0.transaction().ok()?;
        let changed = tx
            .execute(
                "INSERT OR IGNORE INTO entries VALUES(?,?,?,?,?,?,'local',?)",
                params![
                    e.id,
                    e.completed,
                    e.duration,
                    e.device,
                    e.mode,
                    e.locale,
                    body
                ],
            )
            .ok()?;
        if !allowed() {
            return Some(false);
        }
        tx.commit().ok()?;
        Some(changed == 1)
    }
    pub fn delete(&mut self, id: Option<&str>, expected: u64) -> Option<u64> {
        let tx = self.0.transaction().ok()?;
        if let Some(key) = id {
            if !valid_id(key, 32) {
                return None;
            }
            tx.execute("DELETE FROM entries WHERE source='local' AND id=?1", [key])
                .ok()?;
        } else {
            let count: u64 = tx
                .query_row(
                    "SELECT count(*) FROM entries WHERE source='local'",
                    [],
                    |r| r.get(0),
                )
                .ok()?;
            if count != expected {
                return None;
            }
            tx.execute("DELETE FROM entries WHERE source='local'", [])
                .ok()?;
        }
        tx.commit().ok()?;
        self.count()
    }
    pub fn page(&self, query: &str, offset: u32, id: Option<&str>) -> Option<Vec<Value>> {
        if query.len() > 1024 || !offset.is_multiple_of(20) || id.is_some_and(|v| !valid_id(v, 32))
        {
            return None;
        }
        let mut st = self
            .0
            .prepare(
                "SELECT id,completed,duration,device,mode,locale,body FROM entries
             WHERE source='local' AND length(CAST(body AS BLOB))<=65536 AND
             ((?1 IS NOT NULL AND id=?1) OR (?1 IS NULL AND instr(lower(body),lower(?2))>0))
             ORDER BY completed DESC,id DESC LIMIT 21 OFFSET ?3",
            )
            .ok()?;
        let mut rows = st.query(params![id, query, offset]).ok()?;
        let mut result = vec![];
        while let Some(r) = rows.next().ok()? {
            let key: String = r.get(0).ok()?;
            if !valid_id(&key, 32) {
                return None;
            }
            result.push(json!({"id":key,"time":r.get::<_,f64>(1).ok()?,"duration":r.get::<_,u32>(2).ok()?,
                "device":r.get::<_,String>(3).ok()?,"mode":r.get::<_,u8>(4).ok()?,"locale":r.get::<_,String>(5).ok()?,
                "text":r.get::<_,String>(6).ok()?}));
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    #[test]
    fn local_final_text_and_no_audio() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(new_id().unwrap());
        fs::create_dir_all(root.join("Library/Application Support")).unwrap();
        let path = location(&root).join("history.sqlite3");
        assert!(Store::open(&root, false).is_none() && !path.exists());
        let mut s = Store::open(&root, true).unwrap();
        for i in 0..23 {
            let id = format!("{i:032x}");
            let row = || Entry {
                id: &id,
                completed: i as f64,
                duration: 400,
                device: "DOT-1122AA",
                mode: 1,
                locale: "zh_CN",
                text: "  本地 示例 Example  ",
            };
            assert_eq!(s.insert(row(), || false), Some(false));
            assert_eq!(s.insert(row(), || true), Some(true));
            assert_eq!(s.insert(row(), || true), Some(false));
        }
        assert_eq!(s.count(), Some(23));
        let r = Store::open(&root, false).unwrap();
        assert_eq!(r.page("示例", 0, None).unwrap().len(), 21);
        assert_eq!(r.page("example", 20, None).unwrap().len(), 3);
        assert!(r.page("' OR 1=1 --", 0, None).unwrap().is_empty());
        let key = format!("{:032x}", 12);
        assert_eq!(
            r.page("", 0, Some(&key)).unwrap()[0]["text"],
            "本地 示例 Example"
        );
        assert_eq!(s.delete(None, 22), None);
        assert_eq!(s.delete(Some(&key), 23), Some(22));
        assert_eq!(s.delete(None, 22), Some(0));
        assert_eq!(r.count(), Some(0));
        drop(r);
        drop(s);
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(location(&root).read_dir().unwrap().count(), 1);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Store::open(&root, false).is_none());
        fs::remove_file(&path).unwrap();
        symlink(root.join("unexpected"), &path).unwrap();
        assert!(Store::open(&root, true).is_none() && !root.join("unexpected").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
