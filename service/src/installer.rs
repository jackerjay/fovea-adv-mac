//! Only the service owns the authenticated USB link. A fresh request carries
//! one bounded, signed application image. No files, ROM commands or BLE writes.
use crate::{
    ipc::Socket,
    runtime::{Device, Radio},
};
use fovea_adv_core::{
    firmware::Package,
    install::{self, HEADER_SIZE},
    upgrade::{Stage, Target, Transfer},
};
use serde_json::Value;
use std::{
    io::{self, ErrorKind, Read},
    os::unix::net::UnixStream,
};

struct Upload {
    stream: UnixStream,
    deadline: u64,
    approved: Target,
    header: [u8; HEADER_SIZE],
    received: usize,
    data: Vec<u8>,
}
impl Upload {
    // Limit work in each device tick. A stalled peer must not stall heartbeats.
    fn poll<R: Radio>(
        &mut self,
        device: &mut Device<'_, R>,
        now: u64,
    ) -> io::Result<Option<Transfer>> {
        if now >= self.deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        let target = device
            .target()
            .filter(|t| *t == self.approved)
            .ok_or(ErrorKind::InvalidData)?;
        let approval = install::approval(device.snapshot()).ok_or(ErrorKind::InvalidData)?;
        let dst = if self.received < HEADER_SIZE {
            &mut self.header[self.received..]
        } else {
            let offset = self.received - HEADER_SIZE;
            let end = (offset + 65536).min(self.data.len());
            &mut self.data[offset..end]
        };
        match self.stream.read(dst) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => self.received += n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                return Ok(None)
            }
            Err(e) => return Err(e),
        }
        if self.received == HEADER_SIZE {
            let size = install::length(&self.header, &approval).ok_or(ErrorKind::InvalidData)?;
            self.data.resize(size, 0);
        }
        if self.received != HEADER_SIZE + self.data.len() {
            return Ok(None);
        }
        if !install::matches(&self.header, &approval, &self.data) {
            return Err(ErrorKind::InvalidData.into());
        }
        let package = Package::verify(std::mem::take(&mut self.data), target.build())
            .map_err(|_| ErrorKind::InvalidData)?;
        let transfer = Transfer::begin(&self.approved, &target, package, now)
            .map_err(|_| ErrorKind::InvalidData)?;
        // Require a live requester still waiting on this exact connection.
        if !matches!(self.stream.read(&mut [0]),Err(e) if e.kind()==ErrorKind::WouldBlock) {
            return Err(ErrorKind::InvalidData.into());
        }
        install::acknowledge(&mut self.stream)?;
        Ok(Some(transfer))
    }
}

pub struct Installer {
    socket: Socket,
    upload: Option<Upload>,
    transfer: Option<Transfer>,
    result: Option<Value>,
}
impl Installer {
    pub fn new(socket: Socket) -> Self {
        Self {
            socket,
            upload: None,
            transfer: None,
            result: None,
        }
    }
    pub fn active(&self) -> bool {
        self.transfer.is_some() || self.upload.is_some()
    }
    pub fn report(&self, state: &mut Value) {
        if let Some(tx) = &self.transfer {
            state["update"] = tx.progress()
        } else if let Some(result) = &self.result {
            state["update"] = result.clone()
        }
    }
    fn finish(&mut self) {
        if let Some(tx) = &self.transfer {
            if matches!(tx.stage(), Stage::Complete | Stage::Failed(_)) {
                self.result = Some(tx.progress());
                self.transfer = None;
            }
        }
    }
    pub fn offline(&mut self, now: u64) {
        self.upload = None;
        // Never queue a user's approval across a reconnect.
        drop(self.socket.accept());
        if let Some(tx) = &mut self.transfer {
            let _ = tx.next(None, now);
            self.finish();
        } else if self
            .result
            .as_ref()
            .is_some_and(|r| r["stage"] == "complete")
        {
            self.result = None;
        }
    }
    pub fn advance<R: Radio>(&mut self, device: &mut Device<'_, R>, now: u64) {
        let reply = device.upgrade_reply.take();
        if let Some(stream) = self.socket.accept() {
            if !self.active() {
                if let Some(approved) = device.target() {
                    self.upload = Some(Upload {
                        stream,
                        deadline: now + 5000,
                        approved,
                        header: [0; HEADER_SIZE],
                        received: 0,
                        data: vec![],
                    });
                }
            }
        }
        if let Some(upload) = &mut self.upload {
            match upload.poll(device, now) {
                Ok(None) => return,
                Ok(Some(tx)) => {
                    self.transfer = Some(tx);
                    self.result = None;
                }
                Err(_) => {
                    self.upload = None;
                    return;
                }
            }
            self.upload = None;
        } else if let (Some(tx), Some((usb, raw))) = (&mut self.transfer, reply) {
            let _ = tx.reply(usb, &raw, now);
        }
        if let Some(tx) = &mut self.transfer {
            if install::on_device_update(device.snapshot()) {
                tx.stop_for_device_update();
            }
            let target = device.target();
            if tx.stage() == Stage::Restart {
                if let Some(current) = &target {
                    let _ = tx.readback(current, now);
                }
            }
            if let Ok(Some(command)) = tx.next(target.as_ref(), now) {
                if !device.upgrade(&command, now) {
                    // A lost commit receipt still requires a fresh boot report.
                    let _ = tx.next(None, now);
                }
            }
            self.finish();
        }
    }
}
