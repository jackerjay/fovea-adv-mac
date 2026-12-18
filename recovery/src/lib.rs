//! Fixed foreground recovery plans for Cardputer ADV. No serial access in the service.

use fovea_adv_core::firmware::{Package, MAX_IMAGE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Identity = [u8; 32];
const APP0: u32 = 0x10000;
const APP1: u32 = 0x340000;
const SECTOR: u32 = 4096;
pub const TIMEOUT: Duration = Duration::from_secs(120);

pub struct Part<'a> {
    pub offset: u32,
    pub bytes: &'a [u8],
}

pub trait Board {
    fn check(&mut self) -> Result<Identity>;
    fn read_block(&mut self, offset: u32, length: usize) -> Result<Vec<u8>>;
    fn write(&mut self, parts: &[Part<'_>], progress: &mut dyn FnMut(u8)) -> Result<()>;
    fn reset(&mut self) -> bool;
}

#[derive(PartialEq, Eq, Clone, Copy, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    First,
    Rescue,
}
#[derive(PartialEq, Eq, Clone, Copy, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Install,
    Update,
    Rollback,
    Restore,
}
use Action::*;

#[derive(Deserialize)]
struct Image {
    size: usize,
    sha: String,
    #[serde(default)]
    migrate: bool,
}
impl Image {
    fn matches(&self, data: &[u8]) -> bool {
        data.len() == self.size && hex(&digest(data)) == self.sha
    }
}
fn digest(data: &[u8]) -> Identity {
    Sha256::digest(data).into()
}
pub fn hex(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        write!(&mut s, "{b:02x}").unwrap();
    }
    s
}

#[derive(Deserialize)]
struct Catalog {
    version: String,
    build: u32,
    files: BTreeMap<String, Image>,
    known: BTreeMap<String, Image>,
}
pub struct Images {
    catalog: Catalog,
    data: BTreeMap<String, Vec<u8>>,
}
impl Images {
    /// The catalog is compiled into the app. The caller cannot provide a manifest or flash addresses.
    pub fn load(root: &Path) -> Result<Self> {
        if root.is_symlink() || !root.is_dir() {
            return Err("image");
        }
        let catalog: Catalog =
            serde_json::from_str(include_str!("../catalog.json")).map_err(|_| "image")?;
        let mut data = BTreeMap::new();
        for (name, entry) in &catalog.files {
            let path = root.join(name);
            let meta = path.symlink_metadata().map_err(|_| "image")?;
            if !meta.is_file() || meta.len() != entry.size as u64 {
                return Err("image");
            }
            let bytes = fs::read(path).map_err(|_| "image")?;
            if !entry.matches(&bytes) {
                return Err("image");
            }
            if name == "app" {
                let pkg = Package::verify(bytes, 1).map_err(|_| "image")?;
                if pkg.version() != catalog.version
                    || pkg.build() != catalog.build
                    || !catalog.known[&catalog.version].matches(pkg.image())
                {
                    return Err("image");
                }
                data.insert(name.clone(), pkg.image().to_vec());
            } else {
                data.insert(name.clone(), bytes);
            }
        }
        Ok(Self { catalog, data })
    }
    fn target(&self, a: Action) -> String {
        match a {
            Restore => "M5Stack User Demo V0.3".into(),
            Rollback => "DOT ADV R2".into(),
            _ => format!(
                "Fovea ADV {} · {}",
                self.catalog.version, self.catalog.build
            ),
        }
    }
    fn parts(&self, a: Action, slot: u32) -> Vec<Part<'_>> {
        let part = |offset, name: &str| Part {
            offset,
            bytes: self.data[name].as_slice(),
        };
        match a {
            Install => vec![
                part(0, "boot"),
                part(0x8000, "table"),
                part(0xe000, "ota"),
                part(APP0, "app"),
            ],
            Update => vec![part(slot, "app")],
            Rollback => vec![part(slot, "r2")],
            Restore => vec![part(0, "stock")],
        }
    }
}

fn active_slot(selector: &[u8], factory: &[u8]) -> Result<u32> {
    if selector.len() != 8192 || factory.len() != 8192 {
        return Err("slot");
    }
    if selector == factory {
        return Ok(APP0);
    }
    let mut best = None;
    for record in selector.as_chunks::<4096>().0 {
        let word = |at| u32::from_le_bytes(record[at..at + 4].try_into().unwrap());
        let seq = word(0);
        let mut crc = crc32fast::Hasher::new_with_initial(u32::MAX);
        crc.update(&record[..4]);
        if seq == 0
            || seq == u32::MAX
            || crc.finalize() != word(28)
            || record[4..24].iter().chain(&record[32..]).any(|b| *b != 255)
        {
            return Err("slot");
        }
        if word(24) == 2 || (seq == 1 && record == &factory[..4096]) {
            if best == Some(seq) {
                return Err("slot");
            }
            best = Some(seq.max(best.unwrap_or_default()));
        } else if !matches!(word(24), 3 | 4) {
            return Err("slot");
        }
    }
    Ok(if best.ok_or("slot")? % 2 == 1 {
        APP0
    } else {
        APP1
    })
}

// The ROM stub is limited to small blocks on USB Serial/JTAG. Only retry reads on
// recoverable timeouts. Integrity, identity and cancellation errors end the session.
fn read(
    board: &mut dyn Board,
    offset: u32,
    len: usize,
    mut progress: impl FnMut(usize),
) -> Result<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(Vec::with_capacity(len));
    let mut block = 1024;
    while buf.len() < len {
        let n = block.min(len - buf.len());
        match board.read_block(offset + buf.len() as u32, n) {
            Ok(mut data) if data.len() == n => {
                buf.append(&mut data);
                progress(buf.len());
            }
            Err("timeout") if block > 128 => block /= 2,
            Err("timeout") => return Err("serial"),
            Err(reason) => return Err(reason),
            _ => return Err("serial"),
        }
    }
    Ok(buf)
}

#[derive(PartialEq, Eq, Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    id: Identity,
    mode: Mode,
    action: Action,
    slot: u32,
    selector: Identity,
    image: Identity,
}
pub trait Journal {
    fn load(&self, id: &Identity) -> Result<Option<Pending>>;
    fn save(&self, id: &Identity, marker: &Pending) -> Result<()>;
    fn clear(&self, id: &Identity) -> Result<()>;
}
#[derive(PartialEq, Eq, Debug)]
struct Source {
    kind: &'static str,
    current: Option<String>,
    slot: u32,
    selector: Identity,
    contents: Identity,
    actions: Vec<Action>,
}
fn identify(
    board: &mut dyn Board,
    images: &Images,
    mode: Mode,
    pending: Option<&Pending>,
) -> Result<Source> {
    let files = &images.data;
    let stock = &files["stock"];
    let table = read(board, 0x8000, 3072, |_| {})?;
    let stock_table = table[..] == stock[0x8000..0x8c00];
    if !stock_table && table[..] != files["table"] {
        return Err("layout");
    }
    let boot = read(board, 0, 0x8000, |_| {})?;
    let stock_boot = boot[..] == stock[..0x8000];
    let adv_boot = boot[..files["boot"].len()] == files["boot"];
    if !stock_boot && !adv_boot {
        return Err("layout");
    }
    // An interrupted layout replacement can only be repeated on the same chip
    // with both components individually recognized. Never use it to guess an app slot.
    if let Some(p) = pending.filter(|p| matches!(p.action, Install | Restore)) {
        let mut state = Sha256::new();
        state.update(&*table);
        state.update(&*boot);
        state.update(&*read(board, 0xe000, 8192, |_| {})?);
        state.update(&*read(board, APP0, MAX_IMAGE, |_| {})?);
        return Ok(Source {
            kind: "interrupted",
            current: None,
            slot: p.slot,
            selector: p.selector,
            contents: state.finalize().into(),
            actions: vec![p.action],
        });
    }
    if stock_table {
        // The region between the factory table and app contains private data.
        if !stock_boot
            || pending.is_some()
            || read(board, APP0, stock.len() - APP0 as usize, |_| {})?[..] != stock[APP0 as usize..]
        {
            return Err("layout");
        }
        if mode != Mode::First {
            return Err("first");
        }
        return Ok(Source {
            kind: "stock",
            current: Some(images.target(Restore)),
            slot: APP0,
            selector: [0; 32],
            contents: digest(stock),
            actions: vec![Install],
        });
    }
    if !adv_boot {
        return Err("layout");
    }
    let ota = read(board, 0xe000, 8192, |_| {})?;
    let slot = active_slot(&ota, &files["ota"])?;
    let selector = digest(&ota);
    if pending.is_some_and(|p| p.slot != slot || p.selector != selector) {
        return Err("changed");
    }
    let known = &images.catalog.known;
    let n = known.values().map(|x| x.size).max().ok_or("image")?;
    let mut bytes = read(board, slot, n, |_| {})?;
    for (version, entry) in known {
        if entry.matches(&bytes[..entry.size]) {
            let actions = if let Some(p) = pending {
                vec![p.action]
            } else if mode == Mode::First {
                if !entry.migrate {
                    return Err("normal");
                }
                vec![Update]
            } else if version == "R2" {
                vec![Update, Restore]
            } else {
                vec![Update, Rollback, Restore]
            };
            return Ok(Source {
                kind: if version == &images.catalog.version {
                    "app"
                } else {
                    "known"
                },
                current: Some(if version == "R2" {
                    images.target(Rollback)
                } else {
                    format!("Fovea ADV {version}")
                }),
                slot,
                selector,
                contents: digest(&bytes[..entry.size]),
                actions,
            });
        }
    }
    if mode != Mode::Rescue && pending.is_none() {
        return Err("layout");
    }
    bytes.extend_from_slice(&read(board, slot + n as u32, MAX_IMAGE - n, |_| {})?);
    Ok(Source {
        kind: if pending.is_some() {
            "interrupted"
        } else {
            "unknown"
        },
        current: None,
        slot,
        selector,
        contents: digest(&bytes),
        actions: vec![pending.map_or(Update, |p| p.action)],
    })
}

fn compare(
    board: &mut dyn Board,
    parts: &[Part<'_>],
    mut progress: impl FnMut(u8),
) -> Result<bool> {
    let total: usize = parts.iter().map(|p| p.bytes.len()).sum();
    let mut done = 0;
    let mut pct = 0;
    for part in parts {
        let data = read(board, part.offset, part.bytes.len(), |n| {
            let next = ((done + n) * 100 / total) as u8;
            if next != pct {
                progress(next);
                pct = next;
            }
        })?;
        if data[..] != *part.bytes {
            return Ok(false);
        }
        done += data.len();
    }
    Ok(true)
}

pub struct Review {
    id: Identity,
    mode: Mode,
    source: Source,
    pending: Option<Pending>,
    expires: Instant,
}
pub enum Inspection {
    Ready(Box<Review>),
    Verified(Value),
}
fn verified(images: &Images, a: Action, reset: bool) -> Value {
    json!({"stage":"verified","action":a,"target":images.target(a),"reset":reset})
}
pub fn inspect(
    board: &mut dyn Board,
    journal: &dyn Journal,
    images: &Images,
    mode: Mode,
) -> Result<Inspection> {
    let id = board.check()?;
    let pending = journal.load(&id)?;
    if let Some(p) = &pending {
        if p.id != id
            || !matches!(p.slot, APP0 | APP1)
            || (p.action == Install && p.slot != APP0)
            || p.image != digest(images.parts(p.action, p.slot).last().unwrap().bytes)
            || !matches!(
                (p.mode, p.action),
                (Mode::First, Install | Update) | (Mode::Rescue, Update | Rollback | Restore)
            )
        {
            return Err("journal");
        }
        if mode != p.mode {
            return Err(if p.mode == Mode::First {
                "first"
            } else {
                "rescue"
            });
        }
        // Only check for completed writes after verifying that the same layout
        // remains selected. For restore, the expected target is the entire demo.
        let layout_ready = match p.action {
            Restore => {
                read(board, 0x8000, 3072, |_| {})?[..] == images.data["stock"][0x8000..0x8c00]
            }
            Install => true,
            _ => false,
        };
        if layout_ready && compare(board, &images.parts(p.action, p.slot), |_| {})? {
            if board.check()? != id {
                return Err("changed");
            }
            journal.clear(&id)?;
            return Ok(Inspection::Verified(verified(images, p.action, false)));
        }
    }
    let source = identify(board, images, mode, pending.as_ref())?;
    if board.check()? != id {
        return Err("changed");
    }
    if let Some(p) = &pending {
        if matches!(p.action, Update | Rollback) && p.image == source.contents {
            if !compare(board, &images.parts(p.action, p.slot), |_| {})? || board.check()? != id {
                return Err("changed");
            }
            journal.clear(&id)?;
            return Ok(Inspection::Verified(verified(images, p.action, false)));
        }
    }
    Ok(Inspection::Ready(Box::new(Review {
        id,
        mode,
        source,
        pending,
        expires: Instant::now() + TIMEOUT,
    })))
}

impl Review {
    pub fn remaining(&self) -> Duration {
        self.expires.saturating_duration_since(Instant::now())
    }
    pub fn model(&self, images: &Images, port: &str) -> Value {
        let s = &self.source;
        let options:Vec<_>=s.actions.iter().map(|&a|{
            let parts:Vec<_>=images.parts(a,s.slot).iter().map(|p|{
                let end=(p.offset+p.bytes.len() as u32).next_multiple_of(SECTOR)-1;
                json!({"range":format!("0x{:04X}–0x{end:04X}",p.offset),"size":p.bytes.len(),"sha":hex(&digest(p.bytes))})
            }).collect();
            json!({"action":a,"target":images.target(a),"parts":parts})
        }).collect();
        json!({"stage":"review","source":s.kind,"current":s.current,"slot":if s.slot==APP1{"app1"}else{"app0"},
            "chip":hex(&self.id[..4]).to_uppercase(),"port":port,"options":options})
    }
    /// Consumes the review. Reload the pinned inputs after native consent.
    pub fn confirm(
        self,
        a: Action,
        board: &mut dyn Board,
        journal: &dyn Journal,
        root: &Path,
        mut emit: impl FnMut(Value),
    ) -> Result<Value> {
        if self.remaining().is_zero() || !self.source.actions.contains(&a) {
            return Err("expired");
        }
        emit(json!({"stage":"recheck"}));
        let images = Images::load(root)?;
        if board.check()? != self.id
            || journal.load(&self.id)? != self.pending
            || identify(board, &images, self.mode, self.pending.as_ref())? != self.source
            || board.check()? != self.id
        {
            return Err("changed");
        }
        let parts = images.parts(a, self.source.slot);
        if self.pending.is_none() {
            journal.save(
                &self.id,
                &Pending {
                    id: self.id,
                    mode: self.mode,
                    action: a,
                    slot: self.source.slot,
                    selector: self.source.selector,
                    image: digest(parts.last().unwrap().bytes),
                },
            )?;
        }
        emit(json!({"stage":"write","percent":0}));
        board.write(&parts, &mut |p| emit(json!({"stage":"write","percent":p})))?;
        emit(json!({"stage":"verify","percent":0}));
        if !compare(board, &parts, |p| {
            emit(json!({"stage":"verify","percent":p}))
        })? {
            return Err("verify");
        }
        if board.check()? != self.id {
            return Err("changed");
        }
        journal.clear(&self.id)?;
        Ok(verified(&images, a, board.reset()))
    }
}

#[cfg(test)]
mod tests;
