//! Only a peer verified as the owning app may open this channel. Never put
//! keys, SSIDs, file names or data in the shared observer. The owner loop
//! forwards at most one opaque USB fragment per tick and never blocks.
use crate::{
    ipc::Socket,
    runtime::{Device, Radio},
};
use std::{
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
};

pub struct Relay {
    socket: Socket,
    client: Option<Client>,
}
struct Client {
    stream: UnixStream,
    deadline: u64,
    input: Vec<u8>,
    bound: Option<(u64, u64)>,
    waiting: bool,
}
impl Relay {
    pub fn busy(&self) -> bool {
        self.client.is_some()
    }

    pub fn new(socket: Socket) -> Self {
        Self {
            socket,
            client: None,
        }
    }
    pub fn advance(
        &mut self,
        device: &mut Device<'_, impl Radio>,
        now: u64,
        installing: bool,
        owner: impl Fn(&UnixStream) -> bool,
    ) {
        let reply = device.drive_reply.take();
        if self.client.is_none() {
            if let Some(stream) = self.socket.accept().filter(|s| owner(s)) {
                self.client = Some(Client {
                    stream,
                    deadline: now + 3000,
                    input: Vec::new(),
                    bound: None,
                    waiting: false,
                });
            }
        }
        let Some(c) = self.client.as_mut() else {
            return;
        };
        let s = &device.state.data;
        let d = &s["desk"];
        if installing
            || d["drive"] != true
            || s["verified"] != true
            || s["binding"] != "local"
            || d["wifiBusy"] == true
            || d["privateScreen"] == true
            || !device.idle_for_bridge()
            || now > c.deadline
            || !c.tick(device, now, reply)
        {
            self.client = None;
        }
    }
}
impl Client {
    fn tick(&mut self, d: &mut Device<'_, impl Radio>, now: u64, reply: Option<Vec<u8>>) -> bool {
        let mut data = [0; 201];
        match self.stream.read(&mut data) {
            Ok(0) => return false,
            Ok(n) => self.input.extend_from_slice(&data[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(_) => return false,
        }
        if self.bound.is_none() {
            if self.input.len() < 16 {
                return true;
            }
            if self.input.len() != 16 {
                return false;
            }
            let g = u64::from_le_bytes(self.input[..8].try_into().unwrap());
            let u = u64::from_le_bytes(self.input[8..].try_into().unwrap());
            self.bound = Some((g, u));
            self.input.clear();
            if !self.fresh(d) || self.stream.write_all(&*d.drive_key()).is_err() {
                return false;
            }
            // LAN opens directly from the app using only this transient key.
            self.deadline = now + 4000;
            return u != 0;
        }
        if !self.fresh(d) || self.input.len() > 201 {
            return false;
        }
        if self.waiting {
            if !self.input.is_empty() {
                return false;
            }
            if let Some(data) = reply {
                if data.is_empty() || data.len() > 464 {
                    return false;
                }
                let mut msg = (data.len() as u16).to_le_bytes().to_vec();
                msg.extend(data);
                if self.stream.write_all(&msg).is_err() {
                    return false;
                }
                self.waiting = false;
                self.deadline = now + 6000;
            }
            return true;
        }
        if self.input.len() < 2 {
            return true;
        }
        let n = u16::from_le_bytes([self.input[0], self.input[1]]) as usize;
        if !(1..=199).contains(&n) || self.input.len() > n + 2 {
            return false;
        }
        if self.input.len() == n + 2 {
            if !d.send_drive(&self.input[2..], now) {
                return false;
            }
            self.input.clear();
            self.waiting = true;
            self.deadline = now + 22000;
        }
        true
    }
    fn fresh(&self, d: &Device<'_, impl Radio>) -> bool {
        let s = &d.state.data;
        self.bound.is_some_and(|(g, u)| {
            g != 0 && s["generation"] == g && (u == 0 || s["desk"]["usbSession"] == u)
        })
    }
}
