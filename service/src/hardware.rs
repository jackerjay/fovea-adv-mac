//! Platform calls are confined to the owner thread. Only render() is a HAL callback.
use crate::runtime::{Fault, Radio, Result};
use fovea_adv_core::audio::Playback;
use std::{ffi::c_void, fs::File, os::fd::FromRawFd};

type Render = unsafe extern "C" fn(*mut c_void, *mut f32, u32, u64, u64);
extern "C" {
    fn adv_radio_limit() -> i32;
    fn adv_radio_start();
    fn adv_radio_stop();
    fn adv_radio_request(op: u8, id: u8, data: *const u8, n: i32) -> i32;
    fn adv_radio_next(dst: *mut u8, capacity: i32) -> i32;
    fn adv_port_open() -> i32;
    fn adv_port_count() -> i32;
    fn adv_audio_rate() -> i32;
    fn adv_clock_ms() -> u64;
    fn adv_audio_start(rate: i32, player: *mut c_void, cb: Render) -> *mut c_void;
    fn adv_audio_healthy(handle: *mut c_void) -> i32;
    fn adv_audio_close(handle: *mut c_void);
}

pub fn now() -> u64 {
    unsafe { adv_clock_ms() }
}
pub fn ports() -> i32 {
    unsafe { adv_port_count() }
}
pub fn rate() -> i32 {
    unsafe { adv_audio_rate() }
}
pub fn port() -> Option<File> {
    let fd = unsafe { adv_port_open() };
    // The platform transfers ownership of an exclusively locked CDC descriptor.
    (fd >= 0).then(|| unsafe { File::from_raw_fd(fd) })
}
pub struct Bluetooth;
impl Bluetooth {
    pub fn start() -> Self {
        unsafe { adv_radio_start() };
        Self
    }
}
impl Radio for Bluetooth {
    fn next<'a>(&mut self, buf: &'a mut [u8; 514]) -> Result<Option<&'a [u8]>> {
        let n = unsafe { adv_radio_next(buf.as_mut_ptr(), buf.len() as i32) };
        match n {
            0 => Ok(None),
            2..=514 => Ok(Some(&buf[..n as usize])),
            _ => Err(Fault::Offline),
        }
    }
    fn max_write(&self) -> usize {
        unsafe { adv_radio_limit().max(0) as usize }
    }
    fn send(&mut self, op: u8, id: u8, data: &[u8]) -> Result<()> {
        if unsafe { adv_radio_request(op, id, data.as_ptr(), data.len() as i32) } == 1 {
            Ok(())
        } else {
            Err(Fault::Offline)
        }
    }
}
impl Drop for Bluetooth {
    fn drop(&mut self) {
        unsafe { adv_radio_stop() }
    }
}

unsafe extern "C" fn render(ptr: *mut c_void, frames: *mut f32, len: u32, host: u64, when: u64) {
    // HAL checks the layout. The boxed stream lives until AudioUnit disposal.
    let playback = unsafe { &*ptr.cast::<Playback>() };
    let out = unsafe { std::slice::from_raw_parts_mut(frames, len as usize) };
    playback.render(out, now(), host, when);
}
pub struct Output {
    handle: *mut c_void,
    pub playback: Box<Playback>,
}
impl Output {
    pub fn start() -> Result<Self> {
        let rate = rate();
        let playback = Box::new(Playback::new(rate as u32).ok_or(Fault::Audio)?);
        let handle = unsafe {
            adv_audio_start(
                rate,
                std::ptr::from_ref(&*playback).cast_mut().cast(),
                render,
            )
        };
        if handle.is_null() {
            return Err(Fault::Audio);
        }
        Ok(Self { handle, playback })
    }
    pub fn progress(&self) -> Result<u64> {
        self.playback.progress(now).ok_or(Fault::Audio)
    }
    pub fn healthy(&self) -> bool {
        self.progress().is_ok() && unsafe { adv_audio_healthy(self.handle) == 1 }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        unsafe { adv_audio_close(self.handle) }
    }
}
