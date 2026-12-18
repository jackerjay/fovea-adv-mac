// Only connected peripherals, no discovery of unpaired devices. The Rust
// owner authenticates the full identity before enabling any device traffic.
import Foundation
import CoreBluetooth

private let queue = DispatchQueue(label: "com.fovea.adv.service.ble")
private var radio: Radio?
private let dot = CBUUID(string: "52d60001-3236-4d58-b924-a532bcdd3720")
private let battery = CBUUID(string: "180F")
private let level = CBUUID(string: "2A19")

private final class Radio: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    var manager: CBCentralManager!
    var device: CBPeripheral?
    var chars: [UInt8: CBCharacteristic] = [:]
    var waiting = 0
    var events: [Data] = []
    var failed = false

    func start() {
        manager = CBCentralManager(delegate: self, queue: queue,
                                   options: [CBCentralManagerOptionShowPowerAlertKey: false])
    }
    func stop() {
        failed = true
        manager.delegate = nil
        if let p = device { p.delegate = nil; manager.cancelPeripheralConnection(p) }
        events.removeAll()
    }
    func fail(_ code: UInt8 = 1) {
        if failed { return }
        failed = true
        events = [Data([0, code])]
    }
    func emit(_ kind: UInt8, _ id: UInt8, _ body: Data = Data()) {
        if failed { return }
        guard events.count < 128, body.count <= 512 else { fail(); return }
        events.append(Data([kind, id]) + body)
    }
    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        if failed || central.state == .unknown { return }
        guard central.state == .poweredOn else {
            fail(central.state == .unauthorized ? 2 : 3)
            return
        }
        guard device == nil else { return }
        let found = central.retrieveConnectedPeripherals(withServices: [dot]).filter {
            ($0.name ?? "").range(of: "^DOT-[A-F0-9]{6}$", options: .regularExpression) != nil
        }
        guard found.count == 1 else { fail(found.isEmpty ? 4 : 5); return }
        device = found[0]
        central.connect(found[0])
    }
    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        guard peripheral === device, !failed else { return }
        peripheral.delegate = self
        peripheral.discoverServices([dot, battery])
    }
    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) { fail() }
    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) { fail() }
    func peripheral(_ p: CBPeripheral, didModifyServices invalidatedServices: [CBService]) { fail() }
    func peripheral(_ p: CBPeripheral, didDiscoverServices error: Error?) {
        guard let services = p.services, error == nil, services.filter({ $0.uuid == dot }).count == 1 else { fail(); return }
        let relevant = services.filter { $0.uuid == dot || $0.uuid == battery }
        waiting = relevant.count
        for service in relevant { p.discoverCharacteristics(nil, for: service) }
    }
    func peripheral(_ p: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard error == nil || service.uuid == battery else { fail(); return }
        for c in service.characteristics ?? [] {
            if service.uuid == battery && c.uuid == level { chars[15] = c }
            if service.uuid == dot {
                for id in UInt8(2)...14 where c.uuid == CBUUID(string: String(format: "52d600%02x-3236-4d58-b924-a532bcdd3720", id)) {
                    guard chars[id] == nil else { fail(); return }
                    chars[id] = c
                }
            }
        }
        waiting -= 1
        if waiting == 0 {
            guard [2,3,4,5,6,7,8,9,11,12,13,14].allSatisfy({ chars[$0] != nil }),
                  let name = p.name else { fail(6); return }
            emit(1, 0, Data(name.utf8))
        }
    }
    func peripheral(_ p: CBPeripheral, didUpdateValueFor c: CBCharacteristic, error: Error?) {
        guard let id = chars.first(where: { $0.value === c })?.key else { fail(); return }
        guard let data = c.value, error == nil else { if id != 15 { fail() }; return }
        emit(2, id, data)
    }
    func peripheral(_ p: CBPeripheral, didWriteValueFor c: CBCharacteristic, error: Error?) {
        guard let id = chars.first(where: { $0.value === c })?.key, error == nil else { fail(); return }
        emit(3, id)
    }
    func peripheral(_ p: CBPeripheral, didUpdateNotificationStateFor c: CBCharacteristic, error: Error?) {
        guard let id = chars.first(where: { $0.value === c })?.key, error == nil, c.isNotifying else { fail(); return }
        emit(4, id)
    }
    func request(_ kind: UInt8, _ id: UInt8, _ data: Data) -> Bool {
        guard !failed, let p = device, let c = chars[id] else { return id == 15 && !failed }
        switch kind {
        case 1 where [5,6,8,9,11,12,13,15].contains(id): p.readValue(for: c)
        case 2 where [4,7,14].contains(id) && data.count <= p.maximumWriteValueLength(for: .withResponse):
            p.writeValue(data, for: c, type: .withResponse)
        case 3 where [2,3,9,11].contains(id): p.setNotifyValue(true, for: c)
        default: return false
        }
        return true
    }
}

@_cdecl("adv_radio_start")
public func radioStart() { queue.sync { radio?.stop(); radio = Radio(); radio?.start() } }
@_cdecl("adv_radio_stop")
public func radioStop() { queue.sync { radio?.stop(); radio = nil } }
@_cdecl("adv_radio_request")
public func radioRequest(_ kind: UInt8, _ id: UInt8, _ bytes: UnsafePointer<UInt8>, _ n: Int32) -> Int32 {
    queue.sync {
        guard n >= 0, n <= 192, let r = radio else { return 0 }
        return r.request(kind, id, Data(bytes: bytes, count: Int(n))) ? 1 : 0
    }
}
@_cdecl("adv_radio_next")
public func radioNext(_ dst: UnsafeMutablePointer<UInt8>, _ capacity: Int32) -> Int32 {
    queue.sync {
        guard let r = radio, !r.events.isEmpty else { return 0 }
        let data = r.events.removeFirst()
        guard data.count <= capacity else { return -1 }
        data.copyBytes(to: dst, count: data.count)
        return Int32(data.count)
    }
}

@_cdecl("adv_radio_limit")
public func radioLimit() -> Int32 {
    queue.sync {
        guard let p = radio?.device else { return 0 }
        // Keep a complete F4 command in one ATT payload, even for acknowledged writes.
        return Int32(min(192, p.maximumWriteValueLength(for: .withResponse),
                         p.maximumWriteValueLength(for: .withoutResponse)))
    }
}
