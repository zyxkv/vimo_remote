import AppKit
import ApplicationServices
import Foundation
import IOKit.hid

public typealias VibeKeyCb = @convention(c) (UInt16, UInt16, Bool) -> Void

private let vendorId: Int32 = 0x2717
private let productId: Int32 = 0x32B8

private var gKeyCb: VibeKeyCb?
private var keyLogLeft = 20
private let vibeMagic: Int64 = 0x56494245
private var hidGaveUp = false
private var lastEmit: (UInt16, UInt16, Bool, Date)?

private func emitKey(page: UInt16, code: UInt16, pressed: Bool) {
    if let last = lastEmit,
       last.0 == page, last.1 == code, last.2 == pressed,
       Date().timeIntervalSince(last.3) < 0.08 {
        return
    }
    lastEmit = (page, code, pressed, Date())
    if keyLogLeft > 0 {
        keyLogLeft -= 1
        logLine("key page=\(page) code=\(code) pressed=\(pressed)")
    }
    gKeyCb?(page, code, pressed)
}

private func logLine(_ message: String) {
    let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("xiaomi-vibe")
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let url = dir.appendingPathComponent("hid.log")
    let line = "\(ISO8601DateFormatter().string(from: Date())) \(message)\n"
    guard let data = line.data(using: .utf8) else { return }
    if FileManager.default.fileExists(atPath: url.path),
       let handle = try? FileHandle(forWritingTo: url) {
        defer { try? handle.close() }
        _ = try? handle.seekToEnd()
        try? handle.write(contentsOf: data)
    } else {
        try? data.write(to: url)
    }
    NSLog("vibe-keys %@", message)
}

private final class KeyTap {
    static let shared = KeyTap()
    private var started = false
    private var globalMon: Any?
    private var localMon: Any?
    private var manager: IOHIDManager?
    private var hidOpen = false
    private(set) var flags: Int32 = 0

    func start() -> Int32 {
        if !started {
            started = true
        }
        if !hidOpen {
            startHID()
        }
        if globalMon == nil || localMon == nil {
            startNSEvent()
        }
        let newFlags: Int32 = {
            var f: Int32 = 0
            if AXIsProcessTrusted() { f |= 1 }
            if globalMon != nil { f |= 2 }
            if localMon != nil { f |= 4 }
            if hidOpen { f |= 8 }
            return f
        }()
        if newFlags != flags {
            flags = newFlags
            logLine(
                "start ax=\(AXIsProcessTrusted()) flags=\(flags) global=\(globalMon != nil) local=\(localMon != nil)"
            )
        } else {
            flags = newFlags
        }
        return flags
    }

    private func startNSEvent() {
        let mask: NSEvent.EventTypeMask = [.keyDown, .keyUp, .systemDefined]
        if globalMon == nil {
            globalMon = NSEvent.addGlobalMonitorForEvents(matching: mask) { event in
                Self.handle(event)
            }
        }
        if localMon == nil {
            localMon = NSEvent.addLocalMonitorForEvents(matching: mask) { event in
                Self.handle(event)
                return event
            }
        }
        if globalMon == nil {
            logLine("NSEvent global monitor is nil (Accessibility not actually granted to this binary)")
        }
    }

    private static func isOurs(_ event: NSEvent) -> Bool {
        guard let cg = event.cgEvent else { return false }
        return cg.getIntegerValueField(.eventSourceUserData) == vibeMagic
    }

    private static func handle(_ event: NSEvent) {
        if isOurs(event) { return }
        switch event.type {
        case .keyDown, .keyUp:
            if event.isARepeat { return }
            emitKey(page: 0, code: UInt16(event.keyCode), pressed: event.type == .keyDown)
        case .systemDefined:
            guard event.subtype.rawValue == 8 else { return }
            let nx = (event.data1 & 0xFFFF0000) >> 16
            let keyFlags = event.data1 & 0x0000FFFF
            let down = ((keyFlags & 0xFF00) >> 8) == 0x0A
            let usage: UInt16
            switch nx {
            case 0: usage = 0x00E9
            case 1: usage = 0x00EA
            case 7: usage = 0x00E2
            default: return
            }
            emitKey(page: 0x000C, code: usage, pressed: down)
        default:
            break
        }
    }

    private func startHID() {
        if hidOpen || hidGaveUp {
            return
        }
        if let old = manager {
            IOHIDManagerClose(old, IOOptionBits(kIOHIDOptionsTypeNone))
        }
        let mgr = IOHIDManagerCreate(kCFAllocatorDefault, IOOptionBits(kIOHIDOptionsTypeNone))
        manager = mgr
        IOHIDManagerSetDeviceMatching(mgr, nil)
        IOHIDManagerRegisterInputValueCallback(mgr, hidValueCallback, nil)
        IOHIDManagerScheduleWithRunLoop(mgr, CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue)
        let status = IOHIDManagerOpen(mgr, IOOptionBits(kIOHIDOptionsTypeNone))
        if status == kIOReturnSuccess {
            hidOpen = true
            logLine("IOHIDManagerOpen ok")
        } else {
            logLine(String(format: "IOHIDManagerOpen 0x%x (not retrying)", status))
            hidGaveUp = true
        }
    }
}

private func hidValueCallback(
    _ context: UnsafeMutableRawPointer?,
    _ result: IOReturn,
    _ sender: UnsafeMutableRawPointer?,
    _ value: IOHIDValue
) {
    let element = IOHIDValueGetElement(value)
    let device = IOHIDElementGetDevice(element)
    let vid = (IOHIDDeviceGetProperty(device, kIOHIDVendorIDKey as CFString) as? NSNumber)?.int32Value
    let pid = (IOHIDDeviceGetProperty(device, kIOHIDProductIDKey as CFString) as? NSNumber)?.int32Value
    if vid != vendorId || pid != productId {
        return
    }
    let page = UInt16(IOHIDElementGetUsagePage(element))
    let usage = UInt16(IOHIDElementGetUsage(element))
    let pressed = IOHIDValueGetIntegerValue(value) != 0
    emitKey(page: page, code: usage, pressed: pressed)
}

@_cdecl("vibe_keys_start")
public func vibe_keys_start(_ cb: VibeKeyCb) -> Int32 {
    gKeyCb = cb
    if Thread.isMainThread {
        return KeyTap.shared.start()
    }
    var flags: Int32 = 0
    DispatchQueue.main.sync {
        flags = KeyTap.shared.start()
    }
    return flags
}
