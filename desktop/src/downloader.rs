//! macOS adapter for the ESP32-S3 ROM, exclusively owned by a foreground inspection.
//! Flash data never goes through the WebView, a temporary file or a command line.
use espflash::{
    command::Command,
    connection::{Connection, ResetAfterOperation, ResetBeforeOperation, SecurityInfo},
    flasher::{FlashSize, Flasher},
    image_format::Segment,
    target::{efuse::esp32s3 as efuse, Chip, ProgressCallbacks},
};
use fovea_adv_recovery::{Board, Identity, Part, Result};
use md5::{Digest as _, Md5};
use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
use sha2::{Digest, Sha256};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

const S3: Chip = Chip::Esp32s3;
const BAUD: u32 = 115200;
type Port = (String, UsbPortInfo);
fn select(ports: Vec<SerialPortInfo>) -> Result<Port> {
    let mut ports = ports.into_iter().filter_map(|p| {
        let SerialPortType::UsbPort(info) = p.port_type else {
            return None;
        };
        let suffix = p.port_name.strip_prefix("/dev/cu.usbmodem")?;
        if suffix.is_empty()
            || suffix.len() > 60
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || (info.vid, info.pid) != (0x303a, 0x1001)
            || info
                .product
                .as_ref()
                .is_some_and(|v| !v.eq_ignore_ascii_case("USB JTAG/serial debug unit"))
        {
            return None;
        }
        Some((p.port_name, info))
    });
    let port = ports.next().ok_or("noPort")?;
    if ports.next().is_some() {
        return Err("multiple");
    }
    Ok(port)
}
fn port() -> Result<Port> {
    select(serialport::available_ports().map_err(|_| "noPort")?)
}
fn security(sec: SecurityInfo) -> Result<()> {
    if sec.chip_id != Some(9) {
        return Err("chip");
    }
    if sec.flags & 5 != 0 || sec.flash_crypt_cnt != 0 {
        return Err("protected");
    }
    Ok(())
}
fn identity(c: &mut Connection) -> Result<Identity> {
    let mut read = |field| S3.read_efuse_le::<u32>(c, field).map_err(|_| "chip");
    if read(efuse::SECURE_BOOT_EN)? != 0 || read(efuse::SPI_BOOT_CRYPT_CNT)? != 0 {
        return Err("protected");
    }
    if read(efuse::FLASH_CAP)? != 1 {
        return Err("capacity");
    }
    let mac = ((u64::from(read(efuse::MAC1)?) << 32) | u64::from(read(efuse::MAC0)?)).to_be_bytes();
    if mac[2..].iter().all(|x| x == &mac[2]) {
        return Err("chip");
    }
    Ok(Sha256::new()
        .chain_update(b"Fovea ADV USB v1")
        .chain_update(&mac[2..])
        .finalize()
        .into())
}
fn serial_error(error: espflash::Error) -> &'static str {
    // The underlying ConnectionError type isn't exported by espflash 4.7.
    if matches!(&error,espflash::Error::Connection(e) if e.to_string().starts_with("Timeout while running"))
    {
        "timeout"
    } else {
        "serial"
    }
}
fn response(c: &mut Connection) -> Result<Vec<u8>> {
    c.read_flash_response()
        .map_err(serial_error)?
        .ok_or("serial")?
        .value
        .try_into()
        .map_err(|_| "serial")
}
fn block(c: &mut Connection, offset: u32, n: usize) -> Result<Vec<u8>> {
    if !(1..=1024).contains(&n) || offset as usize + n > 8 * 1024 * 1024 {
        return Err("layout");
    }
    // espflash clears the incoming buffer at each command. Keep exactly one block in flight.
    c.command(Command::ReadFlash {
        offset,
        size: n as u32,
        block_size: n as u32,
        max_in_flight: 1,
    })
    .map_err(serial_error)?;
    let data = response(c)?;
    if data.len() != n {
        return Err("serial");
    }
    c.write_raw(n as u32).map_err(serial_error)?;
    // Required stub wire digest. The release is verified separately with SHA-256
    // and ECDSA, and each written byte is independently read back and compared.
    if response(c)? != Md5::digest(&data)[..] {
        return Err("verify");
    }
    Ok(data)
}

pub struct Device {
    port: Port,
    id: Identity,
    flasher: Flasher,
    cancelled: Arc<AtomicBool>,
}
impl Device {
    pub fn open(cancelled: Arc<AtomicBool>) -> Result<Self> {
        let port = port()?;
        let tty = serialport::new(&port.0, BAUD)
            .timeout(Duration::from_secs(3))
            .preserve_dtr_on_open()
            .open_native()
            .map_err(|_| "serial")?;
        if !tty.exclusive() {
            return Err("busy");
        }
        let mut connection = Connection::new(
            tty,
            port.1.clone(),
            ResetAfterOperation::NoResetNoStub,
            ResetBeforeOperation::NoReset,
            BAUD,
        );
        connection.begin().map_err(|_| "serial")?;
        security(connection.security_info(false).map_err(|_| "chip")?)?;
        let id = identity(&mut connection)?;
        if cancelled.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        // Load the built-in RAM stub only after checking ROM identity and protection.
        // Disallow skipping segments and keep the stub alive until readback finishes.
        let flasher = Flasher::connect(connection, true, true, false, Some(S3), None)
            .map_err(|_| "serial")?;
        Ok(Self {
            port,
            id,
            flasher,
            cancelled,
        })
    }
    pub fn name(&self) -> &str {
        &self.port.0
    }
}
impl Board for Device {
    fn check(&mut self) -> Result<Identity> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        if port()? != self.port
            || self.flasher.chip() != S3
            || self.flasher.secure_download_mode()
            || identity(self.flasher.connection())? != self.id
        {
            return Err("changed");
        }
        if !matches!(self.flasher.flash_detect(), Ok(Some(FlashSize::_8Mb))) {
            return Err("capacity");
        }
        Ok(self.id)
    }
    fn read_block(&mut self, offset: u32, n: usize) -> Result<Vec<u8>> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        block(self.flasher.connection(), offset, n)
    }
    fn write(&mut self, parts: &[Part<'_>], progress: &mut dyn FnMut(u8)) -> Result<()> {
        let segments: Vec<_> = parts
            .iter()
            .map(|p| Segment::new(p.offset, p.bytes))
            .collect();
        let mut meter = Meter::new(parts, progress);
        self.flasher
            .write_bins_to_flash(&segments, &mut meter)
            .map_err(|e| {
                if matches!(e, espflash::Error::VerifyFailed) {
                    "verify"
                } else {
                    "serial"
                }
            })?;
        Ok(())
    }
    fn reset(&mut self) -> bool {
        let c = self.flasher.connection();
        S3.can_rtc_wdt_reset(c).unwrap_or(false) && S3.rtc_wdt_reset(c).is_ok()
    }
}

struct Meter<'a> {
    parts: &'a [Part<'a>],
    progress: &'a mut dyn FnMut(u8),
    total: usize,
    size: usize,
    chunks: usize,
    done: usize,
    last: u8,
}
impl<'a> Meter<'a> {
    fn new(parts: &'a [Part<'a>], progress: &'a mut dyn FnMut(u8)) -> Self {
        Self {
            parts,
            progress,
            total: parts.iter().map(|p| p.bytes.len()).sum(),
            size: 0,
            chunks: 1,
            done: 0,
            last: 0,
        }
    }
}
impl ProgressCallbacks for Meter<'_> {
    fn init(&mut self, addr: u32, total: usize) {
        self.chunks = total.max(1);
        self.size = self
            .parts
            .iter()
            .find(|p| p.offset == addr)
            .map_or(0, |p| p.bytes.len());
    }
    fn update(&mut self, current: usize) {
        let pct = ((self.done + self.size * current.min(self.chunks) / self.chunks) * 100
            / self.total.max(1))
        .min(100) as u8;
        if pct > self.last {
            (self.progress)(pct);
            self.last = pct;
        }
    }
    fn verifying(&mut self) {}
    fn finish(&mut self, _: bool) {
        self.done += self.size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::{SerialPort, TTYPort};
    use std::io::{Read, Write};
    fn info() -> UsbPortInfo {
        UsbPortInfo {
            vid: 0x303a,
            pid: 0x1001,
            serial_number: None,
            manufacturer: None,
            product: Some("USB JTAG/serial debug unit".to_owned()),
        }
    }
    fn candidate() -> SerialPortInfo {
        SerialPortInfo {
            port_name: "/dev/cu.usbmodem101".into(),
            port_type: SerialPortType::UsbPort(info()),
        }
    }
    #[test]
    fn restrict_to_one_rom_usb_endpoint() {
        assert_eq!(select(vec![]), Err("noPort"));
        assert_eq!(select(vec![candidate(), candidate()]), Err("multiple"));
        assert!(select(vec![candidate()]).is_ok());
        let mut impostor = candidate();
        impostor.port_name = "/dev/cu.usbmodem../x".into();
        assert_eq!(select(vec![impostor]), Err("noPort"));
        let mut runtime = candidate();
        runtime.port_type = SerialPortType::UsbPort(UsbPortInfo {
            product: Some("Fovea ADV".into()),
            ..info()
        });
        assert_eq!(select(vec![runtime]), Err("noPort"));
    }
    #[test]
    fn refuse_protected_or_unidentified_chips() {
        let s = SecurityInfo {
            flags: 0,
            chip_id: Some(9),
            flash_crypt_cnt: 0,
            key_purposes: [0; 7],
            eco_version: None,
        };
        assert_eq!(security(s), Ok(()));
        for flags in [1, 4, 5] {
            assert_eq!(security(SecurityInfo { flags, ..s }), Err("protected"));
        }
        assert_eq!(
            security(SecurityInfo {
                flash_crypt_cnt: 1,
                ..s
            }),
            Err("protected")
        );
        assert_eq!(security(SecurityInfo { chip_id: None, ..s }), Err("chip"));
    }
    #[test]
    fn segment_progress_is_weighted_and_monotonic() {
        let parts = [
            Part {
                offset: 0,
                bytes: &[0; 1],
            },
            Part {
                offset: 0x8000,
                bytes: &[0; 9],
            },
        ];
        let mut values = vec![];
        let mut report = |p| values.push(p);
        let mut meter = Meter::new(&parts, &mut report);
        meter.init(0, 1);
        meter.update(1);
        meter.finish(false);
        meter.init(0x8000, 2);
        meter.update(1);
        meter.update(1);
        meter.update(2);
        meter.finish(false);
        assert_eq!(values, [10, 50, 100]);
    }
    fn frame(port: &mut TTYPort, bytes: &[u8]) {
        let mut slip = vec![0xc0];
        for b in bytes {
            match b {
                0xc0 => slip.extend([0xdb, 0xdc]),
                0xdb => slip.extend([0xdb, 0xdd]),
                v => slip.push(*v),
            }
        }
        slip.push(0xc0);
        port.write_all(&slip).unwrap();
    }
    #[test]
    fn serial_stub_read_uses_one_ack_and_rejects_bad_digest() {
        // A PTY exercises the actual serialport + espflash framing. No USB enumeration.
        let (mut master, mut slave) = TTYPort::pair().unwrap();
        master.set_timeout(Duration::from_secs(3)).unwrap();
        slave.set_timeout(Duration::from_secs(3)).unwrap();
        let mut c = Connection::new(
            slave,
            info(),
            ResetAfterOperation::NoResetNoStub,
            ResetBeforeOperation::NoReset,
            BAUD,
        );
        let peer = std::thread::spawn(move || {
            for corrupt in [false, true] {
                let mut request = [0u8; 26];
                master.read_exact(&mut request).unwrap();
                assert_eq!(&request[..3], &[0xc0, 0, 0xd2]);
                assert_eq!(&request[9..13], &0x340000u32.to_le_bytes());
                assert_eq!(&request[13..17], &1024u32.to_le_bytes());
                assert_eq!(&request[17..21], &1024u32.to_le_bytes());
                assert_eq!(&request[21..25], &1u32.to_le_bytes());
                frame(&mut master, &[1, 0xd2, 2, 0, 0, 0, 0, 0, 0, 0]);
                let data: Vec<_> = (0..1024).map(|i| i as u8).collect();
                frame(&mut master, &data);
                let mut ack = [0; 6];
                master.read_exact(&mut ack).unwrap();
                assert_eq!(ack, [0xc0, 0, 4, 0, 0, 0xc0]);
                let mut hash = Md5::digest(&data);
                if corrupt {
                    hash[0] ^= 1;
                }
                frame(&mut master, &hash);
            }
            master
        });
        assert_eq!(
            block(&mut c, 0x340000, 1024).unwrap(),
            (0..1024).map(|x| x as u8).collect::<Vec<_>>()
        );
        assert_eq!(block(&mut c, 0x340000, 1024), Err("verify"));
        peer.join().unwrap();
    }
}
