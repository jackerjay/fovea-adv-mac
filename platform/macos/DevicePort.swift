import Foundation
import IOKit
import IOKit.serial
import Darwin

// Enumerating does not open or reset ports. Select only the CDC interface
// below a single running ADV, never an Espressif download-mode interface.
struct ADVPort: Equatable {
    let path: String
    let registryID: UInt64

    private static func property(_ entry: io_registry_entry_t, _ name: String) -> Any? {
        IORegistryEntryCreateCFProperty(entry, name as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
    }

    private static func belongsToADV(_ service: io_registry_entry_t) -> Bool {
        var node = service
        while true {
            var parent: io_registry_entry_t = 0
            let result = IORegistryEntryGetParentEntry(node, kIOServicePlane, &parent)
            if node != service { IOObjectRelease(node) }
            guard result == KERN_SUCCESS else { return false }
            if IOObjectConformsTo(parent, "IOUSBHostDevice") != 0 || IOObjectConformsTo(parent, "IOUSBDevice") != 0 {
                defer { IOObjectRelease(parent) }
                return (property(parent, "idVendor") as? NSNumber)?.intValue == 0x303a &&
                       property(parent, "USB Product Name") as? String == "Fovea ADV"
            }
            node = parent
        }
    }

    static func candidates() -> [ADVPort] {
        guard let match = IOServiceMatching(kIOSerialBSDServiceValue) else { return [] }
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, match, &iter) == KERN_SUCCESS else { return [] }
        defer { IOObjectRelease(iter) }
        var ports: [ADVPort] = []
        while true {
            let entry = IOIteratorNext(iter)
            guard entry != 0 else { break }
            defer { IOObjectRelease(entry) }
            var id: UInt64 = 0
            guard let path = property(entry, kIOCalloutDeviceKey) as? String,
                  path.hasPrefix("/dev/cu.usbmodem"), !path.dropFirst(5).contains("/"),
                  belongsToADV(entry), IORegistryEntryGetRegistryEntryID(entry, &id) == KERN_SUCCESS else { continue }
            ports.append(ADVPort(path: path, registryID: id))
        }
        return IOIteratorIsValid(iter) != 0 ? ports : []
    }

    static func openUnique() -> Int32 {
        let found = candidates()
        guard found.count == 1 else { return -1 }
        // O_EXLOCK acquires the same advisory lease as the existing service.
        let fd = Darwin.open(found[0].path, O_RDWR | O_NOCTTY | O_NOFOLLOW | O_NONBLOCK | O_EXLOCK | O_CLOEXEC)
        guard fd >= 0 else { return -1 }
        guard candidates() == found else { Darwin.close(fd); return -1 }
        return fd
    }
}

@_cdecl("adv_port_count")
public func portCount() -> Int32 { Int32(ADVPort.candidates().count) }

@_cdecl("adv_port_open")
public func portOpen() -> Int32 {
    let fd = ADVPort.openUnique()
    guard fd >= 0 else { return -1 }
    var settings = termios()
    guard isatty(fd) == 1, tcgetattr(fd, &settings) == 0 else { Darwin.close(fd); return -1 }
    cfmakeraw(&settings)
    settings.c_cflag |= tcflag_t(CLOCAL | CREAD)
    settings.c_cflag &= ~tcflag_t(CSTOPB | CRTSCTS)
    withUnsafeMutableBytes(of: &settings.c_cc) {
        $0[Int(VMIN)] = 1
        $0[Int(VTIME)] = 0
    }
    guard cfsetspeed(&settings, speed_t(B115200)) == 0,
          tcsetattr(fd, TCSANOW, &settings) == 0 else { Darwin.close(fd); return -1 }
    return fd
}
