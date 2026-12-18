//! One native approval for one authenticated USB attachment and configuration.
//! Neither file names nor arbitrary firmware commands cross the local socket.
use crate::{
    config::Config,
    firmware::{HEADER, MAX_IMAGE},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, ErrorKind, Read, Write};

pub const PROTOCOL: &str = "U1";
pub const HEADER_SIZE: usize = 72;
pub const MAX_SESSION: u64 = (1 << 52) - 1;
const ACCEPT: u8 = 1;

pub fn active(state: &Value) -> bool {
    matches!(
        state["update"]["stage"].as_str(),
        Some("confirm" | "write" | "verify" | "restart")
    )
}

/// Wi-Fi can be running in the background or showing credentials on the ADV.
/// Either state excludes a simultaneous USB installation.
pub fn on_device_update(s: &Value) -> bool {
    s["desk"]["wifiBusy"] == true || s["desk"]["privateScreen"] == true
}

pub fn approval(s: &Value) -> Option<[u8; 32]> {
    let d = &s["desk"];
    if active(s)
        || s["phase"] != "online"
        || s["binding"] != "local"
        || s["verified"] != true
        || d["updateProtocol"] != PROTOCOL
        || d["direct"] != true
        || d["wired"] != true
        || !matches!(d["usbSession"].as_u64(), Some(1..=MAX_SESSION))
        || !matches!(d["sync"].as_str(), Some("ready" | "saved"))
        || d["recording"] != 0
        || on_device_update(s)
        || matches!(
            s["voice"]["stage"].as_str(),
            Some("speaking" | "draining" | "pausing")
        )
        || d["revision"] != Config::decode(d["config"].as_str()?)?.revision()
    {
        return None;
    }
    let id = json!([
        PROTOCOL,
        s["generation"].as_u64()?,
        d["usbSession"],
        s["name"].as_str()?,
        s["tag"].as_str()?,
        s["firmware"].as_str()?,
        s["firmwareBuild"].as_u64()?,
        d["slot"],
        d["config"]
    ]);
    Some(Sha256::digest(serde_json::to_vec(&id).ok()?).into())
}

fn valid(n: usize) -> bool {
    (HEADER + 257..=HEADER + MAX_IMAGE).contains(&n)
}
pub fn length(header: &[u8; HEADER_SIZE], approval: &[u8; 32]) -> Option<usize> {
    let n = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    (&header[..4] == b"FAU1" && valid(n) && header[8..40] == *approval).then_some(n)
}
pub fn matches(header: &[u8; HEADER_SIZE], approval: &[u8; 32], data: &[u8]) -> bool {
    length(header, approval) == Some(data.len()) && header[40..] == Sha256::digest(data)[..]
}
pub fn acknowledge(out: &mut impl Write) -> io::Result<()> {
    out.write_all(&[ACCEPT])
}
/// A receipt means the owner accepted the request. Only Transfer::readback
/// can report that the update actually succeeded.
pub fn submit(
    stream: &mut (impl Read + Write),
    approval: &[u8; 32],
    data: &[u8],
) -> io::Result<()> {
    if !valid(data.len()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut header = [0; HEADER_SIZE];
    header[..4].copy_from_slice(b"FAU1");
    header[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
    header[8..40].copy_from_slice(approval);
    header[40..].copy_from_slice(&Sha256::digest(data));
    stream.write_all(&header)?;
    stream.write_all(data)?;
    let mut receipt = [0];
    stream.read_exact(&mut receipt)?;
    if receipt != [ACCEPT] {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}
