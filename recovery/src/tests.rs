use super::*;
use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Default)]
struct MemoryJournal(RefCell<Option<Pending>>);
impl Journal for MemoryJournal {
    fn load(&self, _: &Identity) -> Result<Option<Pending>> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, _: &Identity, x: &Pending) -> Result<()> {
        assert!(self.0.borrow().is_none());
        self.0.replace(Some(x.clone()));
        Ok(())
    }
    fn clear(&self, _: &Identity) -> Result<()> {
        self.0.replace(None);
        Ok(())
    }
}
struct Memory {
    data: Vec<u8>,
    id: Identity,
    written: Vec<u32>,
    nvs: bool,
    limit: usize,
    fail: bool,
    corrupt: bool,
    reset: bool,
}
impl Memory {
    fn new() -> Self {
        Self {
            data: vec![0xff; 0x800000],
            id: [40; 32],
            written: vec![],
            nvs: false,
            limit: 1024,
            fail: false,
            corrupt: false,
            reset: false,
        }
    }
    fn put(&mut self, offset: u32, s: &[u8]) {
        let start = offset as usize;
        self.data[start..start + s.len()].copy_from_slice(s);
    }
    fn setup(images: &Images, action: Action) -> Self {
        let mut b = Self::new();
        for p in images.parts(action, APP0) {
            b.put(p.offset, p.bytes);
        }
        b.data[0x9000] = 123;
        b
    }
}
impl Board for Memory {
    fn check(&mut self) -> Result<Identity> {
        Ok(self.id)
    }
    fn read_block(&mut self, offset: u32, n: usize) -> Result<Vec<u8>> {
        assert!(n <= 1024);
        if n > self.limit {
            return Err("timeout");
        }
        let i = offset as usize;
        if i < 0xe000 && i + n > 0x9000 {
            self.nvs = true;
        }
        Ok(self.data[i..i + n].to_vec())
    }
    fn write(&mut self, parts: &[Part<'_>], progress: &mut dyn FnMut(u8)) -> Result<()> {
        for (i, p) in parts.iter().enumerate() {
            self.written.push(p.offset);
            if self.fail {
                self.put(p.offset, &p.bytes[..p.bytes.len() / 2]);
                return Err("serial");
            }
            self.put(p.offset, p.bytes);
            if self.corrupt {
                self.data[p.offset as usize + 1] ^= 1;
            }
            progress(((i + 1) * 100 / parts.len()) as u8);
        }
        Ok(())
    }
    fn reset(&mut self) -> bool {
        self.reset = true;
        true
    }
}
fn fixture() -> (PathBuf, Images, MemoryJournal) {
    let root = PathBuf::from(
        std::env::var_os("FOVEA_RECOVERY_INPUTS").expect("run scripts/desktop_recovery.py --test"),
    );
    let files = Images::load(&root).unwrap();
    (root, files, MemoryJournal::default())
}
fn review(b: &mut Memory, j: &MemoryJournal, i: &Images, m: Mode) -> Box<Review> {
    let Inspection::Ready(r) = inspect(b, j, i, m).unwrap() else {
        panic!("unexpected completion")
    };
    r
}
fn record(seq: u32, state: u32) -> Vec<u8> {
    let mut r = vec![255; 4096];
    r[..4].copy_from_slice(&seq.to_le_bytes());
    r[24..28].copy_from_slice(&state.to_le_bytes());
    let mut crc = crc32fast::Hasher::new_with_initial(u32::MAX);
    crc.update(&r[..4]);
    r[28..32].copy_from_slice(&crc.finalize().to_le_bytes());
    r
}
#[test]
fn selector_never_guesses_pending_duplicate_or_corrupt_boot() {
    let factory = [record(1, u32::MAX), vec![255; 4096]].concat();
    assert_eq!(&factory[28..32], &0x4743989au32.to_le_bytes());
    let pick = |a: Vec<u8>, b: Vec<u8>| active_slot(&[a, b].concat(), &factory);
    assert_eq!(active_slot(&factory, &factory), Ok(APP0));
    assert_eq!(pick(record(1, u32::MAX), record(2, 2)), Ok(APP1));
    assert_eq!(pick(record(3, 3), record(2, 2)), Ok(APP1));
    assert_eq!(pick(record(3, 2), record(4, 4)), Ok(APP0));
    for r in [
        record(3, 0),
        record(3, 1),
        record(2, 2),
        record(0, 2),
        record(3, 9),
    ] {
        assert_eq!(pick(r, record(2, 2)), Err("slot"));
    }
    for i in [0, 5, 28, 33, 4000] {
        let mut r = record(1, 2);
        r[i] ^= 1;
        assert_eq!(pick(r, record(2, 2)), Err("slot"));
    }
    assert_eq!(pick(record(3, 3), record(2, 4)), Err("slot"));
}
#[test]
fn bounded_read_reduces_size_on_stall_only() {
    let mut b = Memory::new();
    b.limit = 128;
    b.data[1028] = 42;
    assert_eq!(read(&mut b, 0, 1029, |_| {}).unwrap()[1028], 42);
    b.limit = 64;
    assert_eq!(read(&mut b, 0, 1024, |_| {}).unwrap_err(), "serial");
}

#[test]
#[ignore = "signed release fixtures"]
fn stock_install_four_ranges_and_private_settings_untouched() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Restore);
    assert_eq!(inspect(&mut b, &j, &i, Mode::Rescue).err(), Some("first"));
    let r = review(&mut b, &j, &i, Mode::First);
    let m = r.model(&i, "synthetic");
    assert_eq!(m["options"].as_array().unwrap().len(), 1);
    assert_eq!(m["options"][0]["parts"][1]["range"], "0x8000–0x8FFF");
    assert_eq!(
        m["options"][0]["parts"][3]["sha"],
        i.catalog.known["0.4.3"].sha
    );
    assert!(!b.nvs);
    let mut events = vec![];
    let v = r
        .confirm(Install, &mut b, &j, &root, |m| events.push(m))
        .unwrap();
    assert_eq!(v["reset"], true);
    assert_eq!(v["stage"], "verified");
    assert_eq!(b.written, [0, 0x8000, 0xe000, APP0]);
    assert_eq!(b.data[0x9000], 123);
    assert!(!b.nvs);
    assert_eq!(events[0]["stage"], "recheck");
    assert_eq!(events.last().unwrap()["percent"], 100);
    assert_eq!(inspect(&mut b, &j, &i, Mode::First).err(), Some("normal"));
    assert!(j.0.borrow().is_none());
}
#[test]
#[ignore = "signed release fixtures"]
fn migration_only_touches_selected_app1_and_rescue_requires_new_consent() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Install);
    b.put(0xf000, &record(2, 2));
    b.put(APP1, &i.data["r2"]);
    let r = review(&mut b, &j, &i, Mode::First);
    assert_eq!(r.source.actions, [Update]);
    assert_eq!(r.source.slot, APP1);
    assert_eq!(
        r.confirm(Restore, &mut b, &j, &root, |_| {}),
        Err("expired")
    );
    assert!(b.written.is_empty());
    review(&mut b, &j, &i, Mode::First)
        .confirm(Update, &mut b, &j, &root, |_| {})
        .unwrap();
    assert_eq!(b.written, [APP1]);
    assert!(!b.nvs);
    let r = review(&mut b, &j, &i, Mode::Rescue);
    assert_eq!(r.source.actions, [Update, Rollback, Restore]);
    r.confirm(Rollback, &mut b, &j, &root, |_| {}).unwrap();
    assert_eq!(b.written, [APP1, APP1]);
    review(&mut b, &j, &i, Mode::Rescue)
        .confirm(Restore, &mut b, &j, &root, |_| {})
        .unwrap();
    assert_eq!(b.written, [APP1, APP1, 0]);
    assert_eq!(b.data[..i.data["stock"].len()], i.data["stock"]);
}
#[test]
#[ignore = "signed release fixtures"]
fn unknown_app_requires_exact_full_slot_rescue() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Install);
    b.data[APP0 as usize] ^= 1;
    assert_eq!(inspect(&mut b, &j, &i, Mode::First).err(), Some("layout"));
    let r = review(&mut b, &j, &i, Mode::Rescue);
    assert_eq!(r.source.kind, "unknown");
    assert_eq!(r.source.actions, [Update]);
    b.data[APP1 as usize - 1] ^= 1;
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("changed"));
    assert!(b.written.is_empty());
    review(&mut b, &j, &i, Mode::Rescue)
        .confirm(Update, &mut b, &j, &root, |_| {})
        .unwrap();
    assert_eq!(b.written, [APP0]);
    assert!(!b.nvs);
}
#[test]
#[ignore = "signed release fixtures"]
fn stale_changed_device_image_or_layout_never_writes() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Install);
    let mut r = review(&mut b, &j, &i, Mode::Rescue);
    r.expires = Instant::now();
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("expired"));
    let r = review(&mut b, &j, &i, Mode::Rescue);
    b.id[0] ^= 1;
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("changed"));
    let r = review(&mut b, &j, &i, Mode::Rescue);
    assert_eq!(
        r.confirm(Update, &mut b, &j, &root.join("missing"), |_| {}),
        Err("image")
    );
    let r = review(&mut b, &j, &i, Mode::Rescue);
    b.put(0xf000, &record(3, 2));
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("changed"));
    b.data[0x8000] ^= 1;
    assert_eq!(inspect(&mut b, &j, &i, Mode::Rescue).err(), Some("layout"));
    assert!(b.written.is_empty());
    assert!(!b.reset);
    assert!(j.0.borrow().is_none());
}
#[test]
#[ignore = "signed release fixtures"]
fn interrupted_transfer_requires_fresh_review_and_no_blind_retry() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Install);
    b.put(APP0, &i.data["r2"]);
    b.fail = true;
    let r = review(&mut b, &j, &i, Mode::First);
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("serial"));
    assert_eq!(b.written, [APP0]);
    assert!(j.0.borrow().is_some());
    assert!(!b.reset);
    b.fail = false;
    assert_eq!(inspect(&mut b, &j, &i, Mode::Rescue).err(), Some("first"));
    let r = review(&mut b, &j, &i, Mode::First);
    assert_eq!(r.source.actions, [Update]);
    assert_eq!(r.source.kind, "interrupted");
    r.confirm(Update, &mut b, &j, &root, |_| {}).unwrap();
    assert_eq!(b.written, [APP0, APP0]);
    assert!(j.0.borrow().is_none());
}
#[test]
#[ignore = "signed release fixtures"]
fn interrupted_verification_does_not_rewrite_or_reset() {
    let (root, i, j) = fixture();
    let mut b = Memory::setup(&i, Install);
    b.corrupt = true;
    let r = review(&mut b, &j, &i, Mode::Rescue);
    assert_eq!(r.confirm(Update, &mut b, &j, &root, |_| {}), Err("verify"));
    assert!(!b.reset);
    assert!(j.0.borrow().is_some());
    b.data[APP0 as usize + 1] ^= 1;
    let Inspection::Verified(v) = inspect(&mut b, &j, &i, Mode::Rescue).unwrap() else {
        panic!()
    };
    assert_eq!(v["reset"], false);
    assert_eq!(b.written, [APP0]);
    assert!(j.0.borrow().is_none());
}
