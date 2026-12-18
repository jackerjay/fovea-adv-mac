import asyncio
import base64
import hmac
import json
from pathlib import Path
import struct
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import adv_control as ctrl
from adv_usb import Wired, packet, sign
from adv_agents import Agents
from adv_hooks import event


class Hooks(unittest.TestCase):
    def setUp(self):
        home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.a = Agents(home / "base", home / "codex")
        self.a.path.parent.mkdir()
        self.original = {"hooks": {"PreToolUse": [{"matcher": "Read", "hooks": [{"type": "command", "command": "echo"}]}]},
                         "keep": True}
        self.a.path.write_text(json.dumps(self.original))

    def test_merge_preserve_remove(self):
        a = self.a
        a.install(True)
        before = a.path.read_bytes()
        a.install(True)
        self.assertTrue(a.installed)
        self.assertEqual(before, a.path.read_bytes())
        self.assertEqual(len(list(a.base.glob("*.backup"))), 1)
        self.assertEqual(json.loads(before)["hooks"]["PreToolUse"][0], self.original["hooks"]["PreToolUse"][0])
        a.install(False)
        self.assertEqual(json.loads(a.path.read_bytes()), self.original)
        self.assertFalse(a.installed)

    def test_invalid_input_is_retained(self):
        self.a.path.write_text("{")
        self.a.request("install")
        self.assertTrue(self.a.error)
        self.assertEqual(self.a.path.read_text(), "{")

    def test_private_events(self):
        a = self.a
        a.install(True)
        info = dict(hook_event_name="PreToolUse", tool_name="shell", tool_input={"command":"secret"},
                    prompt="secret", cwd="/Users/private", session_id="private")
        e = event(info, False)
        self.assertEqual(e, dict(tool="Shell", source=1, state=1, text=""))
        self.assertNotIn("secret", str(event(info, True)))
        self.assertEqual(event(dict(info,hook_event_name="PermissionRequest"),False)["state"],2)
        self.assertEqual(event(dict(info,hook_event_name="Interrupt"),False)["state"],3)
        self.assertEqual(event(dict(info,hook_event_name="PostToolUse",tool_response={"is_error": True}),False)["state"],5)
        stop = dict(hook_event_name="Stop", last_assistant_message="done")
        self.assertEqual(event(stop, False)["text"], "")
        payload = json.dumps(event(stop, True))
        self.assertEqual(a.receive(payload)["text"], "")
        a.request("excerpts")
        self.assertEqual(a.receive(payload)["text"], "done")
        self.assertEqual(event(dict(stop,last_assistant_message="sk-neverrelay"), True)["text"], "")
        a.request("private")
        self.assertFalse(a.recent)
        self.assertIsNone(a.receive(json.dumps(dict(e, tool="bad"))))


class UsbTests(unittest.TestCase):
    def test_same_vectors_as_device(self):
        nonce = bytes([1])*16
        key = hmac.digest(bytes([43])+bytes(31),nonce,"sha256")
        self.assertEqual(packet(key,0,1,nonce,b"U4")[-16:].hex(),"4445974912ce75a7df3e84296c8fa2d7")
        self.assertEqual(packet(key,1,1).hex(),"4834000001010000008c1fc4cac2049fc39ab9a90466431427")

    def test_mac_nonce_fragmentation_tamper_replay_unplug(self):
        statuses, frames, lost, written = [], [], [], []
        session = SimpleNamespace(_session=b"k"*32)
        u = Wired(session, statuses.append, lambda: lost.append(True))
        u.frame = lambda sender, v: frames.append(v)
        u.port = SimpleNamespace(write=lambda b: written.append(b) or len(b),close=lambda:None)
        nonce = b"r"*16
        key = hmac.digest(session._session,nonce,"sha256")
        hello = packet(key,0,1,nonce,b"U4")
        u.accept(b"noise"+packet(b"x"*32,0,1,nonce,b"U4"))
        self.assertFalse(u.key)
        u.accept(hello[:9])
        self.assertFalse(u.key)
        u.accept(hello[9:])
        self.assertEqual(u.key,key)
        self.assertFalse(u.online)
        u.send(1)
        self.assertEqual(written[0],packet(key,1,1))
        ack = packet(key,1,2,bytes(33),b"U4")
        u.accept(ack+ack)
        self.assertTrue(u.online)
        self.assertEqual(len(statuses),1)
        frame = packet(key,2,3,b"audio",b"U4")
        u.accept(frame[:-1]+bytes([frame[-1]^255]))
        self.assertEqual(frames,[])
        u.accept(frame+frame)
        self.assertEqual(frames,[b"audio"])
        u.disconnect()
        self.assertEqual(lost,[True])
        with self.assertRaises(ConnectionError):
            u.send(2,b"reply")


class Peer:
    mtu_size = 99
    is_connected = True
    def __init__(self):
        self.key = b"z"*32
        self.blob = struct.pack("<4B3I",1,1,12,0,7,0xd2000000,0xd2000519)+b"\xff"*448
        self.rev,self.serial,self.out = 7,0,b""
        self.commands=[]
        self.subscribed = {}
        self.result = b""
        self.code,self.break_read = 1,False
        self.session = SimpleNamespace(receipt=b"proof", _session=self.key)
        self.reader = SimpleNamespace(client=self,receipt=b"proof",snapshot={},closed=asyncio.Event(),
                                      guard=asyncio.Lock(),_publish=lambda:None)
    async def start_notify(self,char,fn):
        self.subscribed[char]=fn
    async def stop_notify(self,char):
        del self.subscribed[char]
    async def read_gatt_char(self,char):
        return {ctrl.CONFIG:self.blob,ctrl.RESULT:self.result,
                ctrl.STATE:bytes([1,16,self.rev,0,0,2,0,0,1,0,12,0])+ctrl.REV.pack(self.rev),
                ctrl.ROUTES:bytes([1,16,1,0,1,0,0,0,15,0,2,2,2,2,0,0])}[char]
    async def write_gatt_char(self,char,data,response):
        assert char==ctrl.COMMAND and response and data[:2]==b"F4"
        assert len(data)<=self.mtu_size-3 and data[-16:]==sign(self.key,data[:-16])
        assert ctrl.REV.unpack_from(data,2)[0]==self.serial+1
        self.serial+=1
        cmd=data[6:-16]
        self.commands.append(cmd)
        if cmd[0]==1:
            assert int.from_bytes(cmd[5:7],"little")==len(self.out)
            self.out+=cmd[7:]
        elif cmd[0]==2:
            if self.code==1:
                self.rev+=1
                if not self.break_read:
                    self.blob=self.out[:4]+ctrl.REV.pack(self.rev)+self.out[8:]
            self.result=cmd[1:5]+bytes([self.code])+ctrl.REV.pack(self.rev)


class ControlTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.enterContext(patch("adv_usb.connect",return_value=None))
        self.peer=Peer()
        self.control=ctrl.Control(self.peer.reader,self.peer.session)
        self.addAsyncCleanup(self.control.close)
        await self.until("ready")

    async def until(self,stage):
        async with asyncio.timeout(1):
            while self.control.data["sync"]!=stage:
                await asyncio.sleep(.005)

    def change(self):
        raw=self.peer.blob[:-2]+b"\x06\x08"
        self.control.request(base64.b64encode(raw).decode())
        return raw

    async def test_running_slot_is_explicit_and_never_inferred_from_build(self):
        raw = bytearray(await self.peer.read_gatt_char(ctrl.STATE))
        for bits, expected in ((0, None), (4, None), (12, "app0"), (20, "app1"), (28, None), (0, None)):
            raw[11] = bits | 3
            self.assertTrue(self.control.observe(ctrl.STATE, raw))
            self.assertEqual(self.control.data["slot"], expected)
            self.assertEqual(self.control.data["direct"], bool(bits & 4))
            self.assertTrue(self.control.data["screen"] and self.control.data["english"])

    async def test_preview_needs_capability_and_stops_while_recording(self):
        c=self.control
        # 0.4.0 does not opt in, even when a client requests the screen.
        c.preview(lambda _:None)
        await c.screen_commands()
        self.assertFalse(self.peer.commands)
        raw=bytearray(await self.peer.read_gatt_char(ctrl.STATE))
        raw[11]=3
        c.notify(ctrl.STATE, raw)
        self.assertTrue(c.data["screen"] and c.data["english"])
        async with asyncio.timeout(1):
            while len(self.peer.commands)<2:
                await asyncio.sleep(.005)
        self.assertEqual(self.peer.commands[0],struct.pack("<BI",4,c.screen.token))
        self.assertEqual(self.peer.commands[1][0],5)
        self.assertTrue(0<=int.from_bytes(self.peer.commands[1][1:],"little")<86400)
        c.data["recording"]=1
        c.preview(None)
        self.assertEqual(c.screen.token,0)
        await c.screen_commands()
        self.assertEqual(len(self.peer.commands),2)
        c.data["recording"]=0
        async with asyncio.timeout(1):
            while len(self.peer.commands)<3:
                await asyncio.sleep(.005)
        self.assertEqual(self.peer.commands[-1],bytes([4,0,0,0,0]))

    async def test_signed_fragments_and_readback(self):
        raw=self.change()
        await self.until("saved")
        self.assertEqual(self.peer.out,raw)
        self.assertEqual(self.control.data["revision"],8)
        self.assertEqual(base64.b64decode(self.control.data["config"]),self.peer.blob)
        await self.control.close()
        self.assertFalse(self.peer.subscribed)

    async def test_conflict_does_not_retry(self):
        self.peer.code=3
        self.change()
        await self.until("conflict")
        self.assertEqual(self.peer.rev,7)
        self.assertEqual(len(self.peer.out),464)

    async def test_mismatched_readback(self):
        self.peer.break_read=True
        self.change()
        await self.until("mismatch")

    async def test_sequence_rollover_old_and_malformed(self):
        c=self.control
        c.seq[ctrl.STATE]=65535
        b=bytearray(await self.peer.read_gatt_char(ctrl.STATE))
        b[2:4]=b"\0\0"
        self.assertTrue(c.observe(ctrl.STATE,b))
        b[2:4]=b"\xff\xff"
        self.assertFalse(c.observe(ctrl.STATE,b))
        self.assertFalse(c.observe(ctrl.STATE,b[:15]))
        c.data["recording"]=2
        self.change()
        self.assertEqual(c.data["sync"],"busy")
        self.assertEqual(self.peer.serial,0)
