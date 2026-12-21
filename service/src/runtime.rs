//! One authenticated BLE session owns voice, telemetry and its optional USB link.
//! All writes are typed. Reconnect discards the old HMAC counters and decoder.
use crate::{
    ipc,
    telemetry::{wall, Telemetry},
};
use fovea_adv_core::{
    agent::Update,
    audio::{Player, Reply, Route, BEAT},
    config::Config,
    edit::{Action, Outcome, Request, Transfer},
    screen::Screen,
    session::{Challenge, Reject, Session, Status},
    upgrade::Target,
    usb::Link,
    usb_health::{Health, Loss},
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::Mutex,
};

#[derive(Debug, PartialEq)]
pub enum Fault {
    Offline,
    Audio,
    Incompatible,
    Denied,
    PoweredOff,
    Searching,
    Multiple,
    Identity,
}
impl Fault {
    pub fn phase(&self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Audio => "unavailable",
            Self::Incompatible => "incompatible",
            Self::Denied => "denied",
            Self::PoweredOff => "poweredOff",
            Self::Searching => "searching",
            Self::Multiple => "select",
            Self::Identity => "changed",
        }
    }
}
impl From<Reject> for Fault {
    fn from(reason: Reject) -> Self {
        // A valid bridge may still have an unexpired heartbeat after sleep.
        if reason == Reject::Busy {
            Self::Offline
        } else {
            Self::Identity
        }
    }
}
pub type Result<T> = std::result::Result<T, Fault>;
pub trait Radio {
    fn next<'a>(&mut self, buf: &'a mut [u8; 514]) -> Result<Option<&'a [u8]>>;
    fn max_write(&self) -> usize;
    fn send(&mut self, op: u8, id: u8, data: &[u8]) -> Result<()>;
    fn read(&mut self, id: u8) -> Result<()> {
        self.send(1, id, &[])
    }
    fn write(&mut self, id: u8, data: &[u8]) -> Result<()> {
        self.send(2, id, data)
    }
    fn subscribe(&mut self, id: u8) -> Result<()> {
        self.send(3, id, &[])
    }
}
fn failed(id: u8) -> Fault {
    match id {
        2 => Fault::Denied,
        3 => Fault::PoweredOff,
        4 => Fault::Searching,
        5 => Fault::Multiple,
        6 => Fault::Incompatible,
        _ => Fault::Offline,
    }
}
// One ADV audio notification is 96 bytes, before the ATT overhead.
const VOICE_BYTES: usize = 96;
pub struct Connect {
    generation: u64,
    enrollment: crate::pairing::Enrollment,
    step: (u8, u8),
    name: Vec<u8>,
    auth: Option<Challenge>,
    session: Option<Session>,
    pub early: VecDeque<Vec<u8>>,
}
impl Connect {
    pub fn new(generation: u64) -> Self {
        Self {
            generation,
            enrollment: Default::default(),
            step: (1, 0),
            name: vec![],
            auth: None,
            session: None,
            early: VecDeque::new(),
        }
    }
    // A waiting user is allowed to idle. An unanswered BLE read still has
    // the normal connection deadline. No unsolicited proposal or retries.
    pub fn poll(&mut self, r: &mut impl Radio, server: &mut ipc::Server, now: u64) -> Result<bool> {
        if let Some(model) = self.enrollment.snapshot.take() {
            server.publish(&model);
        }
        if self.step != (0, 6) {
            return Ok(false);
        }
        if let Some(request) = server.take_pair() {
            self.enrollment.request(request);
        }
        if now >= self.enrollment.due {
            r.read(6)?;
            self.step = (2, 6);
        }
        Ok(true)
    }
    pub fn advance(
        &mut self,
        r: &mut impl Radio,
        event: &[u8],
        keys: &Path,
        pinned: &mut Option<[u8; 16]>,
        now: u64,
        start_audio: impl FnOnce() -> bool,
    ) -> Result<Option<(Session, Status)>> {
        let [kind, id, data @ ..] = event else {
            return Err(Fault::Incompatible);
        };
        if *kind == 0 {
            return Err(failed(*id));
        }
        if (*kind, *id) != self.step {
            if self.session.is_some() && *kind == 2 && matches!(id, 2 | 3) && self.early.len() < 64
            {
                self.early.push_back(event.to_vec());
                return Ok(None);
            }
            return Err(Fault::Incompatible);
        }
        self.step = match self.step {
            (1, 0) => {
                self.name = data.to_vec();
                r.read(5)?;
                (2, 5)
            }
            (2, 5) if data == b"DOT2/16000/IMA" => {
                r.read(6)?;
                (2, 6)
            }
            (2, 6) if self.session.is_some() => {
                let status = Status::parse(data)?;
                let session = self.session.take().unwrap();
                session.check(&status, true)?;
                return Ok(Some((session, status)));
            }
            (2, 6) if self.auth.is_some() => {
                let status = Status::parse(data)?;
                let session = self.auth.take().unwrap().complete(&status)?;
                self.enrollment.verified(keys, &status.device)?;
                *pinned = Some(status.device);
                // Open the sink only after authentication and before requesting
                // either audio characteristic. An unusable sink still leaves
                // this same session available for keyboard, management and LCD.
                if r.max_write() < VOICE_BYTES || !start_audio() {
                    return Ok(Some((session, status)));
                }
                self.session = Some(session);
                r.subscribe(2)?;
                (4, 2)
            }
            (2, 6) => {
                let status = Status::parse(data)?;
                if self.name != status.name().as_bytes()
                    || pinned.is_some_and(|d| d != status.device)
                {
                    return Err(Fault::Identity);
                }
                use crate::pairing::Action;
                let key = match self
                    .enrollment
                    .observe(keys, &status, self.generation, now)?
                {
                    Action::Poll => {
                        self.step = (0, 6);
                        return Ok(None);
                    }
                    Action::Send(payload) => {
                        r.write(7, &payload[..])?;
                        self.step = (3, 7);
                        return Ok(None);
                    }
                    Action::Authenticate(k) => k,
                };
                self.enrollment.snapshot =
                    Some(serde_json::json!({"phase":"connecting","generation":self.generation}));
                let mut nonce = [0; 16];
                getrandom::fill(&mut nonce).map_err(|_| Fault::Offline)?;
                let challenge = Challenge::new(
                    &key,
                    &status,
                    pinned.as_ref().unwrap_or(&status.device),
                    nonce,
                )?;
                r.write(7, &challenge.request)?;
                self.auth = Some(challenge);
                (3, 7)
            }
            (3, 7) => {
                r.read(6)?;
                (2, 6)
            }
            (4, 2) => {
                r.subscribe(3)?;
                (4, 3)
            }
            (4, 3) => {
                r.write(4, &self.session.as_mut().unwrap().control(BEAT)?)?;
                (3, 4)
            }
            (3, 4) => {
                r.read(6)?;
                (2, 6)
            }
            _ => return Err(Fault::Incompatible),
        };
        Ok(None)
    }
}

pub trait Port: Read + Write {}
impl<T: Read + Write> Port for T {}
struct Batch {
    packets: Vec<(u8, Vec<u8>)>,
    drained: bool,
}
struct Usb {
    id: u64,
    port: Box<dyn Port>,
    link: Link,
    last_poll: u64,
    gap: u64,
}
impl Usb {
    fn write(&mut self, data: &[u8]) -> std::result::Result<(), Loss> {
        match self.port.write(data) {
            Ok(n) if n == data.len() => Ok(()),
            Ok(_) => Err(Loss::ShortWrite),
            Err(_) => Err(Loss::WriteError),
        }
    }
    fn send(&mut self, kind: u8, body: &[u8]) -> std::result::Result<(), Loss> {
        let data = self
            .link
            .command(kind, body)
            .map_err(|_| Loss::RequestError)?;
        self.write(&data)
    }
    fn read(&mut self, now: u64, health: &mut Health) -> std::result::Result<Batch, Loss> {
        self.gap = now.saturating_sub(self.last_poll);
        self.last_poll = now;
        // The CDC descriptor is nonblocking. A screen burst may put a control
        // packet behind the first read. Bound work even for a noisy candidate.
        let mut buf = [0; 16 * 1024];
        let mut n = 0;
        let mut drained = false;
        for _ in 0..16 {
            match self.port.read(&mut buf[n..]) {
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    drained = true;
                    break;
                }
                Ok(0) | Err(_) => return Err(Loss::ReadError),
                Ok(size) => {
                    n += size;
                    if n == buf.len() {
                        break;
                    }
                }
            }
        }
        let mut packets = vec![];
        let late = self.link.overdue(now);
        let beat = self
            .link
            .poll_batch(now, &buf[..n], drained, |k, data| {
                packets.push((k, data.to_vec()))
            })
            .map_err(|_| {
                if self.link.lease_expired(now) {
                    Loss::LeaseExpired
                } else if self.link.peer_challenge() {
                    Loss::NewChallenge
                } else {
                    Loss::Heartbeat
                }
            })?;
        if late && !self.link.overdue(now) {
            health.recovered();
        }
        if let Some(b) = beat {
            self.write(&b)?;
        }
        Ok(Batch {
            packets,
            drained: drained && !self.link.partial_control(),
        })
    }
}

pub enum Input<'a> {
    Voice(&'a Mutex<Player>),
    Silent(&'static str),
}
pub struct Device<'a, R> {
    device: [u8; 16],
    pub upgrade_reply: Option<(u64, Vec<u8>)>,
    card_reply: Option<Vec<u8>>,
    pub drive_reply: Option<Vec<u8>>,
    radio: R,
    session: Session,
    player: Option<&'a Mutex<Player>>,
    capacity: bool,
    usb: Option<Usb>,
    usb_health: Health,
    screen: Option<Screen>,
    pub frame: Option<Value>,
    pub state: Telemetry,
    pending: VecDeque<Option<Reply>>,
    last: u64,
    checked: u64,
    status_pending: bool,
    beat: u64,
    refresh: u64,
    config_due: u64,
    edit: Option<Transfer>,
    reload: Option<(Route, u64)>,
    finished: Option<Outcome>,
    management_pending: Option<u64>,
    screen_due: u64,
    agent_due: u64,
    clock_sent: Option<(Route, bool, u64)>,
    open_due: u64,
    changed: bool,
}
impl<'a, R: Radio> Device<'a, R> {
    pub fn new(
        mut radio: R,
        session: Session,
        status: &Status,
        input: Input<'a>,
        generation: u64,
        now: u64,
    ) -> Result<Self> {
        let mut state = Telemetry::online(generation, status);
        let player = match input {
            Input::Voice(player) => Some(player),
            Input::Silent(reason) => {
                state.silent(reason);
                None
            }
        };
        session.check(status, player.is_some())?;
        if status.ready() != player.is_some() {
            return Err(Fault::Identity);
        }
        radio.subscribe(9)?;
        radio.subscribe(11)?;
        radio.read(8)?;
        for id in [9, 11, 15] {
            radio.read(id)?
        }
        Ok(Self {
            capacity: radio.max_write() >= VOICE_BYTES,
            device: status.device,
            upgrade_reply: None,
            card_reply: None,
            drive_reply: None,
            radio,
            session,
            player,
            usb: None,
            usb_health: Health::default(),
            screen: None,
            frame: None,
            state,
            pending: VecDeque::new(),
            last: now,
            checked: now,
            status_pending: false,
            beat: now,
            refresh: now + 5000,
            config_due: 0,
            edit: None,
            reload: None,
            finished: None,
            management_pending: None,
            screen_due: 0,
            agent_due: 0,
            clock_sent: None,
            open_due: now,
            changed: true,
        })
    }
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    pub fn player(&self) -> Option<&Mutex<Player>> {
        self.player
    }
    #[cfg(test)]
    pub fn radio(&mut self) -> &mut R {
        &mut self.radio
    }
    pub fn open<P: Port + 'static>(&mut self, now: u64, port: impl FnOnce() -> Option<P>) {
        // Playback can be idle while the BLE tail write is still in flight.
        // Leave that transaction on BLE before opening a new USB session.
        if self.usb.is_none()
            && now >= self.open_due
            && self.idle_for_bridge()
            && !matches!(self.state.data["desk"]["recording"].as_u64(), Some(1..=3))
        {
            self.open_due = now + 2000;
            if let Some(port) = port() {
                self.usb = Some(Usb {
                    id: getrandom::u64()
                        .map(|x| (x & fovea_adv_core::install::MAX_SESSION).max(1))
                        .unwrap_or(0),
                    port: Box::new(port),
                    link: self.session.usb(now),
                    last_poll: now,
                    gap: 0,
                });
            }
        }
    }
    fn unplug(&mut self, now: u64, reason: Loss) {
        if let Some(usb) = &self.usb {
            // Ignore a port candidate until we have actually proved its identity.
            if let Some(age) = usb.link.ack_age(now) {
                self.usb_health.lost(reason, age, usb.gap);
            }
        }
        self.changed = true;
        self.usb = None;
        self.upgrade_reply = None;
        self.card_reply = None;
        self.drive_reply = None;
        self.state.data["desk"]["usbSession"] = Value::Null;
        self.state.data["desk"]["updateProtocol"] = Value::Null;
        if self.edit.as_ref().is_some_and(|e| e.route() == Route::Usb)
            || self.reload.is_some_and(|(route, _)| route == Route::Usb)
        {
            self.finish(Outcome::Unknown);
        }
        self.state.wired(false);
        if let Some(player) = self.player {
            player.lock().unwrap().disconnect(Route::Usb)
        }
        if self
            .screen
            .as_ref()
            .is_some_and(|s| s.route() == Route::Usb)
        {
            self.screen = None;
            self.frame = None
        }
        self.open_due = now + 1800;
        self.config_due = 0;
        self.refresh = now;
    }
    pub fn drive_key(&self) -> zeroize::Zeroizing<[u8; 32]> {
        self.session.drive_key()
    }
    pub fn send_drive(&mut self, data: &[u8], now: u64) -> bool {
        self.wire(9, data, now)
    }
    fn wire(&mut self, kind: u8, data: &[u8], now: u64) -> bool {
        let Some(usb) = &mut self.usb else {
            return false;
        };
        match usb.send(kind, data) {
            Ok(()) => true,
            Err(reason) => {
                self.unplug(now, reason);
                false
            }
        }
    }
    fn reply(&mut self, reply: Reply, now: u64) -> Result<()> {
        self.changed = true;
        if reply.route == Route::Usb {
            let ok = self.wire(2, &reply.bytes, now);
            self.player
                .ok_or(Fault::Audio)?
                .lock()
                .unwrap()
                .acknowledged(&reply, ok);
        } else {
            let bytes = reply.bytes;
            self.pending.push_back(Some(reply));

            self.radio.write(4, &self.session.control(bytes)?)?;
        }
        Ok(())
    }
    fn audio(&mut self, route: Route, data: &[u8], now: u64) -> Result<()> {
        let Some(player) = self.player else {
            return Ok(());
        };
        self.changed |= data.get(1) != Some(&2);
        let reply = player.lock().unwrap().receive(route, data, now);
        if let Some(reply) = reply {
            self.reply(reply, now)?
        }
        Ok(())
    }
    fn pixels(&mut self, route: Route, data: &[u8], now: u64) {
        if let Some(frame) = self
            .screen
            .as_mut()
            .and_then(|s| s.receive(data, route, now))
        {
            self.frame = Some(frame)
        }
    }
    pub fn event(&mut self, event: &[u8], now: u64) -> Result<()> {
        self.changed |= !matches!(event, [2, 2 | 3, ..] | [2, 9, 245, 1, ..]);
        match event {
            [0, reason, ..] => return Err(failed(*reason)),
            [2, 2 | 3, body @ ..] => self.audio(Route::Ble, body, now)?,
            [2, 6, body @ ..] => {
                let st = Status::parse(body)?;
                // Physical Fn+P resets BridgeProof and the old session.
                if st.device == self.device && st.window() {
                    return Err(Fault::Offline);
                }
                self.session.check(&st, false)?;
                if st.ready() != self.player.is_some() {
                    return Err(Fault::Offline);
                }
                self.status_pending = false;
                self.state.data["statusAt"] = wall().into();
                self.checked = now;
            }
            [2, 8, body @ ..] => self.state.info(body),
            [2, 9, body @ ..] if body.starts_with(&[245, 1]) => self.pixels(Route::Ble, body, now),
            [2, id @ (9 | 11), body @ ..] => self.state.report(*id, body),
            [2, 12, body @ ..] => self.readback(Route::Ble, body, now),
            [2, 13, body @ ..] => self.receipt(Route::Ble, body, now),
            // 0x2A19 is optional. On a fresh ADV boot NimBLE can return an
            // empty value until the first sample. The read may also finish
            // after the USB handshake. Never synthesize a level or timestamp.
            [2, 15, body @ ..] => match body {
                [level] => self.state.battery(*level, Route::Ble),
                [] => {
                    let count = &mut self.state.data["desk"]["emptyBleBatteryReads"];
                    *count = count.as_u64().unwrap_or(0).saturating_add(1).into();
                }
                _ => (),
            },
            [3, 4] => {
                if let Some(reply) = self.pending.pop_front().ok_or(Fault::Offline)? {
                    self.player
                        .ok_or(Fault::Audio)?
                        .lock()
                        .unwrap()
                        .acknowledged(&reply, true)
                }
            }
            [3, 14] => self.management_pending = None,
            [4, 9 | 11] => (),
            _ => return Err(Fault::Incompatible),
        }
        Ok(())
    }
    fn serial(&mut self, now: u64) -> Result<bool> {
        let Some(usb) = &mut self.usb else {
            return Ok(true);
        };
        let Batch { packets, drained } = match usb.read(now, &mut self.usb_health) {
            Ok(batch) => batch,
            Err(reason) => {
                self.unplug(now, reason);
                return Ok(true);
            }
        };
        self.state.wired(usb.link.online());
        let id = usb.id;
        if usb.link.online() && id != 0 {
            self.state.data["desk"]["usbSession"] = id.into();
            self.state.data["desk"]["updateProtocol"] = fovea_adv_core::install::PROTOCOL.into();
        }
        for (kind, data) in packets {
            if self.usb.is_none() {
                break;
            }
            self.changed |= matches!(kind, 1 | 3 | 5);
            match kind {
                1 if data.len() == 33 => {
                    self.state.report(9, &data[..16]);
                    self.state.report(11, &data[16..32]);
                    self.state.battery(data[32], Route::Usb)
                }
                2 => self.audio(Route::Usb, &data, now)?,
                3 => self.readback(Route::Usb, &data, now),
                5 => self.receipt(Route::Usb, &data, now),
                6 => self.pixels(Route::Usb, &data, now),
                9 => self.drive_reply = Some(data),
                8 => {
                    self.card_reply = Some(if self.card_reply.is_some() {
                        vec![]
                    } else {
                        data
                    })
                }
                // Two replies for one outstanding request are a protocol error.
                7 => {
                    self.upgrade_reply = Some((
                        id,
                        if self.upgrade_reply.is_some() {
                            vec![]
                        } else {
                            data
                        },
                    ))
                }
                _ => (),
            }
        }
        Ok(drained)
    }
    pub fn idle_for_bridge(&self) -> bool {
        self.edit.is_none()
            && self.reload.is_none()
            && self.finished.is_none()
            && self.pending.iter().all(Option::is_none)
            && self
                .player
                .is_none_or(|p| p.lock().unwrap().active().is_none())
    }
    pub fn target(&mut self) -> Option<Target> {
        if self.edit.is_some()
            || self.reload.is_some()
            || self.finished.is_some()
            || self.management_pending.is_some()
            || self.screen.is_some()
            || self
                .player
                .is_some_and(|p| p.lock().unwrap().active().is_some())
        {
            return None;
        }
        let id = self.usb.as_ref()?.id;
        Target::capture(self.device, id, self.snapshot())
    }
    pub fn advance_card(
        &mut self,
        card: &mut fovea_adv_core::card::Card,
        now: u64,
        updating: bool,
    ) {
        let live = self
            .usb
            .as_ref()
            .filter(|u| u.link.online() && self.state.route() == Route::Usb)
            .map(|u| u.id)
            .filter(|&n| n != 0);
        if updating {
            card.disable();
        }
        let idle = !updating
            && self.idle_for_bridge()
            && self.state.idle()
            && self.state.data["desk"]["wifiBusy"] != true;
        if let Some(body) = card.next(now, live, idle, self.card_reply.take().as_deref()) {
            if !self.wire(8, &body, now) {
                card.observe(true, None);
            }
        }
    }
    pub fn upgrade(&mut self, body: &[u8], now: u64) -> bool {
        self.wire(7, body, now)
    }
    fn send_ble(&mut self, body: &[u8], now: u64) -> Result<()> {
        self.radio.write(14, &self.session.management(body)?)?;
        self.management_pending = Some(now);
        Ok(())
    }
    pub fn submit(&mut self, request: Request, now: u64) -> std::result::Result<(), Outcome> {
        request.check(self.snapshot())?;
        if self.edit.is_some() || self.reload.is_some() || self.finished.is_some() {
            return Err(Outcome::Busy);
        }
        let route = self.state.route();
        if let Some(draft) = request.draft() {
            let tx = getrandom::u32().map_err(|_| Outcome::Unavailable)?.max(1);
            self.edit = Some(Transfer::new(
                draft,
                tx,
                route,
                self.radio.max_write(),
                now,
            )?);
            self.state.data["desk"]["sync"] = "saving".into();
        } else {
            self.reload = Some((route, now + 2500));
            self.state.data["desk"]["sync"] = "reading".into();
            self.config_due = now;
        }
        Ok(())
    }
    fn finish(&mut self, status: Outcome) {
        self.edit = None;
        self.reload = None;
        self.finished = Some(status);
        self.state.data["desk"]["sync"] = status.label().into();
        if matches!(
            status,
            Outcome::Unknown | Outcome::Conflict | Outcome::Mismatch
        ) {
            self.state.data["desk"]["config"] = Value::Null;
        }
    }
    pub fn completion(&mut self) -> Option<Outcome> {
        self.finished.take()
    }
    fn receipt(&mut self, route: Route, raw: &[u8], now: u64) {
        if let Some(tx) = &mut self.edit {
            if let Err(status) = tx.receipt(route, raw, now) {
                self.finish(status)
            }
        }
    }
    fn readback(&mut self, route: Route, raw: &[u8], now: u64) {
        let rev = raw
            .try_into()
            .ok()
            .and_then(Config::from_bytes)
            .map(|cfg| cfg.revision());
        let current = self.state.data["desk"]["revision"].as_u64().unwrap_or(0);
        if let Some(tx) = &self.edit {
            let Some(status) = tx.readback(route, raw, now) else {
                return;
            };
            if status != Outcome::Saved {
                self.finish(status);
                return;
            }
            if current > u64::from(tx.revision() + 1) {
                self.finish(Outcome::Conflict);
                return;
            }
            self.state.data["desk"]["revision"] = (tx.revision() + 1).into();
            self.state.config(raw);
            self.finish(Outcome::Saved);
        } else if let Some((origin, until)) = self.reload {
            if origin != route {
                return;
            }
            if now >= until || rev.is_none_or(|r| u64::from(r) < current) {
                self.finish(Outcome::Unknown);
                return;
            }
            self.state.data["desk"]["revision"] = rev.unwrap().into();
            self.state.config(raw);
            self.finish(Outcome::Ready);
        } else if self.state.needs_config() && self.state.data["desk"]["sync"] == "reading" {
            self.state.config(raw)
        }
    }
    fn advance_edit(&mut self, now: u64, quiet: bool) -> Result<()> {
        if let Some((route, until)) = self.reload {
            if now >= until {
                self.finish(Outcome::Unknown)
            } else if self.config_due <= now && quiet {
                self.config_due = until;
                self.fetch_config(route, now)?;
            }
            return Ok(());
        }
        let Some(tx) = &mut self.edit else {
            return Ok(());
        };
        let route = tx.route();
        if !tx.committed() {
            if !quiet
                || !self.state.idle()
                || self.state.data["desk"]["privateScreen"] == true
                || self.state.data["desk"]["wifiBusy"] == true
            {
                self.finish(Outcome::Busy);
                return Ok(());
            }
            if self.state.data["desk"]["revision"] != tx.revision() {
                self.finish(Outcome::Conflict);
                return Ok(());
            }
        }
        let action = match tx.next(now, self.management_pending.is_none()) {
            Ok(Some(action)) => action,
            Ok(None) => return Ok(()),
            Err(status) => {
                self.finish(status);
                return Ok(());
            }
        };
        match (route, action) {
            (Route::Usb, Action::Send(data)) => {
                self.wire(4, &data, now);
            }
            (Route::Ble, Action::Send(data)) => self.send_ble(&data, now)?,
            (Route::Usb, Action::Receipt) => {
                self.wire(5, &[], now);
            }
            (Route::Ble, Action::Receipt) => self.radio.read(13)?,
            (_, Action::Readback) => self.fetch_config(route, now)?,
        }
        Ok(())
    }
    fn fetch_config(&mut self, route: Route, now: u64) -> Result<()> {
        if route == Route::Usb {
            self.wire(3, &[], now);
        } else {
            self.radio.read(12)?
        }
        Ok(())
    }
    fn preview(&mut self, now: u64, view: bool) -> Result<()> {
        let route = self.state.route();
        if self.management_pending.is_some() {
            if !view {
                self.frame = None
            }
            return Ok(());
        }
        let body = if !view {
            self.frame = None;
            if self.screen.take().is_none() {
                return Ok(());
            }
            [4, 0, 0, 0, 0]
        } else {
            if self.screen.as_ref().is_none_or(|s| s.route() != route) {
                let token = getrandom::u32().map_err(|_| Fault::Offline)?.max(1);
                self.screen = Screen::new(route, token, now + 2300);
                self.frame = None;
            } else if now < self.screen_due {
                return Ok(());
            }
            self.screen_due = now + 800;
            self.screen.as_mut().unwrap().renew(now + 2300)
        };
        if route == Route::Usb {
            self.wire(4, &body, now);
        } else {
            self.send_ble(&body, now)?
        }
        Ok(())
    }
    pub fn relay(&mut self, update: Update, now: u64) -> Result<bool> {
        if now < self.agent_due
            || self.management_pending.is_some()
            || self.edit.is_some()
            || self.reload.is_some()
            || !self.state.idle()
            || !self.state.data["desk"]["config"].is_string()
            || self
                .player
                .is_some_and(|p| p.lock().unwrap().active().is_some())
        {
            return Ok(false);
        }
        let keyed = self.state.data["desk"]["agentTasks"] == true;
        if self.state.route() == Route::Usb {
            self.wire(4, &update.packet(wall() as u32, 90, keyed), now);
        } else {
            let body = update.packet(
                wall() as u32,
                self.radio.max_write().saturating_sub(22),
                keyed,
            );
            if body.len() + 22 > self.radio.max_write() {
                return Ok(false);
            }
            self.send_ble(&body, now)?;
        }
        self.agent_due = now + 100;
        Ok(true)
    }
    // Independent of the preview lease. Only an authenticated, idle session
    // may send time. A new owner or a route change gets an immediate sample.
    pub fn sync_time(
        &mut self,
        now: u64,
        sample: impl FnOnce() -> Option<(u32, i32)>,
    ) -> Result<()> {
        let route = self.state.route();
        let desk = &self.state.data["desk"];
        let Some(utc) = desk["clockUTC"].as_bool() else {
            return Ok(()); // Wait for INFO before choosing a wire format.
        };
        if self
            .clock_sent
            .is_some_and(|(last, mode, due)| last == route && mode == utc && now < due)
            || (!utc && desk["clockLocal"] != true)
            || !desk["config"].is_string()
            || desk["wifiBusy"] == true
            || self.management_pending.is_some()
            || !self.state.idle()
            || !self.idle_for_bridge()
        {
            return Ok(());
        }
        let Some((epoch @ 1_704_067_200..=4_102_444_799, offset @ -43_200..=50_400)) = sample()
        else {
            return Ok(());
        };
        let mut packet = [0u8; 7];
        packet[0] = 5;
        let body = if utc {
            if offset % 60 != 0 {
                return Ok(());
            }
            packet[1..5].copy_from_slice(&epoch.to_le_bytes());
            packet[5..].copy_from_slice(&((offset / 60) as i16).to_le_bytes());
            &packet[..]
        } else {
            let today = (i64::from(epoch) + i64::from(offset)).rem_euclid(86_400) as u32;
            packet[1..5].copy_from_slice(&today.to_le_bytes());
            &packet[..5]
        };
        if route == Route::Usb {
            if !self.wire(4, body, now) {
                return Ok(());
            }
        } else {
            if body.len() + 22 > self.radio.max_write() {
                return Ok(());
            }
            self.send_ble(body, now)?;
        }
        self.clock_sent = Some((route, utc, now + 60_000));
        Ok(())
    }
    pub fn check_clock(&self, now: u64) -> Result<()> {
        if now < self.last
            || now - self.last >= 1450
            || now < self.checked
            || now - self.checked >= 5000
            || self
                .management_pending
                .is_some_and(|sent| now.saturating_sub(sent) > 2500)
            || self.pending.len() >= 8
        {
            return Err(Fault::Offline);
        }
        Ok(())
    }
    // Apply both transports under the previous consent before evaluating IPC.
    // If a budget is spent, keep draining on the next turn without admitting
    // new commands. Clock and lease checks still apply during a backlog.
    pub fn ingest(&mut self, now: u64) -> Result<bool> {
        self.check_clock(now)?;
        let mut buf = [0u8; 514];
        let mut serial = None;
        for _ in 0..48 {
            let Some(event) = self.radio.next(&mut buf)? else {
                return serial.map_or_else(|| self.serial(now), Ok);
            };
            // An unplug and a new BLE Begin may arrive together. Retire the
            // old USB player first, keeping every utterance on its own route.
            if serial.is_none() && matches!(event, [2, 2 | 3, ..]) {
                serial = Some(self.serial(now)?);
            }
            self.event(event, now)?;
        }
        if serial.is_none() {
            self.serial(now)?;
        }
        Ok(false)
    }
    #[cfg(test)]
    pub fn tick(&mut self, now: u64, host: u64, view: bool) -> Result<()> {
        if self.ingest(now)? {
            self.dispatch(now, host, view)?;
        }
        Ok(())
    }
    pub fn dispatch(&mut self, now: u64, host: u64, view: bool) -> Result<()> {
        self.check_clock(now)?;
        self.last = now;
        let (reply, quiet) = if let Some(player) = self.player {
            let mut player = player.lock().unwrap();
            let reply = player.poll(now, host);
            (reply, player.active().is_none())
        } else {
            (None, true)
        };
        if let Some(reply) = reply {
            self.reply(reply, now)?
        }
        if now - self.beat >= 900 {
            if self.player.is_some() {
                self.radio.write(4, &self.session.control(BEAT)?)?;
                self.pending.push_back(None);
            }
            self.beat = now;
            if !self.status_pending {
                self.radio.read(6)?;
                self.status_pending = true;
            }
        }
        // Keep the heartbeat and signed status above on schedule. An optional
        // read burst shares the BLE queue with the final playback receipt.
        if now >= self.refresh && quiet && self.pending.iter().all(Option::is_none) {
            if self.state.route() == Route::Ble {
                for id in [9, 11, 15] {
                    self.radio.read(id)?
                }
            }
            if self.state.data["firmware"].is_null() {
                self.radio.read(8)?
            }
            self.refresh = now + 5000
        }
        if self.edit.is_some() || self.reload.is_some() {
            self.preview(now, false)?;
            self.advance_edit(now, quiet)?;
            return Ok(());
        }
        if quiet
            && self.state.idle()
            && now >= self.config_due
            && self.state.needs_config()
            && self.state.data["desk"]["sync"] == "reading"
        {
            self.config_due = now + 2000;
            self.fetch_config(self.state.route(), now)?;
        }
        self.preview(
            now,
            view && quiet
                && self.state.idle()
                && self.state.data["desk"]["screen"] == true
                && self.state.data["desk"]["privateScreen"] != true,
        )?;
        Ok(())
    }
    pub fn snapshot(&mut self) -> &Value {
        self.state.data["desk"]["usbHealth"] = serde_json::json!(self.usb_health);
        if let Some(p) = self.player {
            self.state.voice(&p.lock().unwrap())
        }
        self.state.data["voice"]["protocol"] = fovea_adv_core::bridge::PROTOCOL.into();
        self.state.data["voice"]["capacity"] = self.capacity.into();
        if !self.capacity && self.player.is_none() && self.state.data["voice"]["audio"] == "ready" {
            self.state.data["voice"]["error"] = "mtu".into();
        }
        self.state.freshness();
        self.state.data["desk"]["cardUsb"] = (self.state.route() == Route::Usb).into();
        if self.edit.is_some() {
            self.state.data["desk"]["sync"] = "saving".into()
        }
        &self.state.data
    }
}
impl<R> Drop for Device<'_, R> {
    fn drop(&mut self) {
        let Some(player) = self.player else { return };
        let mut player = player.lock().unwrap();
        player.disconnect(Route::Ble);
        player.disconnect(Route::Usb);
        for reply in self.pending.drain(..).flatten() {
            player.acknowledged(&reply, false)
        }
    }
}
