import AppKit
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import IOSurface
import QuartzCore
import ScreenCaptureKit

@available(macOS 13.0, *)
final class PresenterBridge: NSObject, SCStreamOutput {
    static let shared = PresenterBridge()

    private var presenterWindow: NSWindow?
    private var videoLayer: CALayer?
    private var cursorLayer: CALayer?
    private var stream: SCStream?
    private var lastAllowedIds: [UInt64] = []
    private var lastDisplayId: UInt32 = CGMainDisplayID()
    private var lastShowDesktop: Bool = true
    private var isFrozen: Bool = false
    private let videoQueue = DispatchQueue(label: "com.hiddengem.sckit.video", qos: .userInteractive)

    func initialize() {
        DispatchQueue.main.async {
            if self.presenterWindow != nil { return }
            let rect = NSRect(x: 120, y: 120, width: 1280, height: 720)
            let win = NSWindow(
                contentRect: rect,
                styleMask: [.titled, .closable, .miniaturizable, .resizable],
                backing: .buffered,
                defer: false
            )
            win.title = "Display Presenter"
            win.isReleasedWhenClosed = false
            win.backgroundColor = NSColor(calibratedRed: 0.09, green: 0.10, blue: 0.12, alpha: 1.0)

            let rootView = NSView(frame: rect)
            rootView.wantsLayer = true
            let vLayer = CALayer()
            vLayer.frame = rootView.bounds
            vLayer.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
            vLayer.contentsGravity = .resizeAspect
            rootView.layer?.addSublayer(vLayer)

            let cLayer = CALayer()
            cLayer.bounds = CGRect(x: 0, y: 0, width: 20, height: 20)
            cLayer.cornerRadius = 10
            cLayer.backgroundColor = NSColor.white.cgColor
            cLayer.borderColor = NSColor.black.cgColor
            cLayer.borderWidth = 2.0
            cLayer.isHidden = true
            rootView.layer?.addSublayer(cLayer)

            win.contentView = rootView
            win.makeKeyAndOrderFront(nil)

            self.presenterWindow = win
            self.videoLayer = vLayer
            self.cursorLayer = cLayer
        }
    }

    func presenterWindowId() -> UInt64 {
        return UInt64(presenterWindow?.windowNumber ?? 0)
    }

    func setPresenterVisible(_ visible: Bool) {
        DispatchQueue.main.async {
            if visible {
                self.presenterWindow?.orderFront(nil)
            } else {
                self.presenterWindow?.orderOut(nil)
            }
        }
    }

    func setStageMonitor(x: Int32, y: Int32, w: Int32, h: Int32, fullscreen: Bool) {
        DispatchQueue.main.async {
            guard let win = self.presenterWindow else { return }
            if fullscreen {
                win.styleMask = [.borderless]
                win.level = .normal
                let mainH = NSScreen.screens.first?.frame.height ?? 1080
                let flippedY = mainH - CGFloat(y) - CGFloat(h)
                win.setFrame(NSRect(x: CGFloat(x), y: flippedY, width: CGFloat(w), height: CGFloat(h)), display: true)
                win.orderFront(nil)
            } else {
                win.styleMask = [.titled, .closable, .miniaturizable, .resizable]
                win.setFrame(NSRect(x: 120, y: 120, width: 1280, height: 720), display: true)
            }
        }
    }

    func updateFrame(
        displayId: UInt32,
        allowedIds: [UInt64],
        monX: Int32,
        monY: Int32,
        monW: Int32,
        monH: Int32,
        cursorX: Int32,
        cursorY: Int32,
        cursorVisible: Bool,
        frozen: Bool,
        showDesktop: Bool
    ) {
        self.isFrozen = frozen

        // Update smart cursor overlay on the Presenter
        DispatchQueue.main.async {
            guard let cLayer = self.cursorLayer, let vLayer = self.videoLayer else { return }
            if !cursorVisible || frozen || monW <= 0 || monH <= 0 {
                cLayer.isHidden = true
            } else {
                let normX = CGFloat(cursorX - monX) / CGFloat(monW)
                let normY = 1.0 - (CGFloat(cursorY - monY) / CGFloat(monH))
                let bounds = vLayer.bounds
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                cLayer.position = CGPoint(x: normX * bounds.width, y: normY * bounds.height)
                cLayer.isHidden = false
                CATransaction.commit()
            }
        }

        if frozen { return }

        if allowedIds != lastAllowedIds || displayId != lastDisplayId || showDesktop != lastShowDesktop || stream == nil {
            lastAllowedIds = allowedIds
            lastDisplayId = displayId
            lastShowDesktop = showDesktop
            rebuildStream(displayId: displayId, allowedIds: Set(allowedIds), showDesktop: showDesktop)
        }
    }

    private func rebuildStream(displayId: UInt32, allowedIds: Set<UInt64>, showDesktop: Bool) {
        Task {
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                guard let display = content.displays.first(where: { $0.displayID == displayId }) ?? content.displays.first else {
                    return
                }
                let selfPid = ProcessInfo.processInfo.processIdentifier

                let filter: SCContentFilter
                if showDesktop {
                    // Exclude all non-allowed normal app windows + self windows, keeping real desktop wallpaper & icons!
                    let excludedWindows = content.windows.filter { win in
                        let isSelf = win.owningApplication?.processID == selfPid
                        if isSelf { return true }
                        if win.windowLayer != 0 { return false }
                        return !allowedIds.contains(UInt64(win.windowID))
                    }
                    filter = SCContentFilter(display: display, excludingWindows: excludedWindows)
                } else {
                    let includedWindows = content.windows.filter { win in
                        let isSelf = win.owningApplication?.processID == selfPid
                        return !isSelf && allowedIds.contains(UInt64(win.windowID))
                    }
                    filter = SCContentFilter(display: display, including: includedWindows)
                }
                let cfg = SCStreamConfiguration()
                cfg.width = Int(display.width)
                cfg.height = Int(display.height)
                cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
                cfg.showsCursor = false
                cfg.pixelFormat = kCVPixelFormatType_32BGRA

                if let existing = self.stream {
                    try await existing.updateContentFilter(filter)
                    try await existing.updateConfiguration(cfg)
                } else {
                    let newStream = SCStream(filter: filter, configuration: cfg, delegate: nil)
                    try newStream.addStreamOutput(self, type: .screen, sampleHandlerQueue: self.videoQueue)
                    try await newStream.startCapture()
                    self.stream = newStream
                }
            } catch {
                // Permission not granted yet or display changed; retry on next update
            }
        }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        if type != .screen || isFrozen { return }
        guard let imageBuffer = CMSampleBufferGetImageBuffer(sampleBuffer),
              let surface = CVPixelBufferGetIOSurface(imageBuffer)?.takeUnretainedValue() else {
            return
        }
        DispatchQueue.main.async {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            self.videoLayer?.contents = surface
            CATransaction.commit()
        }
    }
}

@_cdecl("hg_mac_init")
public func hg_mac_init() {
    if #available(macOS 13.0, *) {
        PresenterBridge.shared.initialize()
    }
}

@_cdecl("hg_mac_presenter_window_id")
public func hg_mac_presenter_window_id() -> UInt64 {
    if #available(macOS 13.0, *) {
        return PresenterBridge.shared.presenterWindowId()
    }
    return 0
}

@_cdecl("hg_mac_set_presenter_visible")
public func hg_mac_set_presenter_visible(_ visible: Bool) {
    if #available(macOS 13.0, *) {
        PresenterBridge.shared.setPresenterVisible(visible)
    }
}

@_cdecl("hg_mac_set_stage_monitor")
public func hg_mac_set_stage_monitor(_ x: Int32, _ y: Int32, _ w: Int32, _ h: Int32, _ fullscreen: Bool) {
    if #available(macOS 13.0, *) {
        PresenterBridge.shared.setStageMonitor(x: x, y: y, w: w, h: h, fullscreen: fullscreen)
    }
}

@_cdecl("hg_mac_update_frame")
public func hg_mac_update_frame(
    _ displayId: UInt32,
    _ allowedPtr: UnsafePointer<UInt64>?,
    _ allowedCount: Int32,
    _ monX: Int32,
    _ monY: Int32,
    _ monW: Int32,
    _ monH: Int32,
    _ cursorX: Int32,
    _ cursorY: Int32,
    _ cursorVisible: Bool,
    _ frozen: Bool,
    _ showDesktop: Bool
) {
    if #available(macOS 13.0, *) {
        var ids: [UInt64] = []
        if let ptr = allowedPtr, allowedCount > 0 {
            ids = Array(UnsafeBufferPointer(start: ptr, count: Int(allowedCount)))
        }
        PresenterBridge.shared.updateFrame(
            displayId: displayId,
            allowedIds: ids,
            monX: monX,
            monY: monY,
            monW: monW,
            monH: monH,
            cursorX: cursorX,
            cursorY: cursorY,
            cursorVisible: cursorVisible,
            frozen: frozen,
            showDesktop: showDesktop
        )
    }
}

@_cdecl("hg_mac_enumerate_windows_json")
public func hg_mac_enumerate_windows_json() -> UnsafeMutablePointer<CChar>? {
    let selfPid = ProcessInfo.processInfo.processIdentifier
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
        return strdup("[]")
    }

    var result: [[String: Any]] = []
    for item in list {
        guard let layer = item[kCGWindowLayer as String] as? Int, layer == 0 else { continue }
        guard let winId = item[kCGWindowNumber as String] as? UInt64,
              let pid = item[kCGWindowOwnerPID as String] as? Int32,
              let ownerName = item[kCGWindowOwnerName as String] as? String,
              let boundsDict = item[kCGWindowBounds as String] as? [String: Any] else {
            continue
        }
        let title = (item[kCGWindowName as String] as? String) ?? ownerName
        let x = Int((boundsDict["X"] as? Double) ?? 0)
        let y = Int((boundsDict["Y"] as? Double) ?? 0)
        let w = Int((boundsDict["Width"] as? Double) ?? 0)
        let h = Int((boundsDict["Height"] as? Double) ?? 0)
        if w < 20 || h < 20 { continue }

        result.append([
            "id": winId,
            "pid": UInt32(max(0, pid)),
            "process_name": ownerName,
            "title": title.isEmpty ? ownerName : title,
            "bounds": ["left": x, "top": y, "right": x + w, "bottom": y + h],
            "z_order": result.count,
            "is_minimized": false,
            "is_self": pid == selfPid
        ])
    }

    guard let data = try? JSONSerialization.data(withJSONObject: result),
          let str = String(data: data, encoding: .utf8) else {
        return strdup("[]")
    }
    return strdup(str)
}

@_cdecl("hg_mac_enumerate_monitors_json")
public func hg_mac_enumerate_monitors_json() -> UnsafeMutablePointer<CChar>? {
    var result: [[String: Any]] = []
    let mainId = CGMainDisplayID()
    let screens = NSScreen.screens
    let primaryHeight = Int(screens.first?.frame.height ?? 1080)

    for (idx, screen) in screens.enumerated() {
        let num = (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value ?? mainId
        let f = screen.frame
        let left = Int(f.origin.x)
        let top = primaryHeight - Int(f.origin.y + f.height)
        let w = Int(f.width)
        let h = Int(f.height)
        let isPrimary = (num == mainId)
        result.append([
            "id": UInt64(num),
            "name": isPrimary ? "Display \(idx + 1) (Primary) \(w)x\(h)" : "Display \(idx + 1) (\(w)x\(h))",
            "bounds": ["left": left, "top": top, "right": left + w, "bottom": top + h],
            "is_primary": isPrimary
        ])
    }

    guard let data = try? JSONSerialization.data(withJSONObject: result),
          let str = String(data: data, encoding: .utf8) else {
        return strdup("[]")
    }
    return strdup(str)
}

@_cdecl("hg_mac_focus_pid")
public func hg_mac_focus_pid(_ pid: UInt32) -> Bool {
    guard let app = NSRunningApplication(processIdentifier: pid_t(pid)) else { return false }
    return app.activate(options: [.activateIgnoringOtherApps])
}

@_cdecl("hg_mac_sample_cursor")
public func hg_mac_sample_cursor(_ outX: UnsafeMutablePointer<Int32>, _ outY: UnsafeMutablePointer<Int32>) {
    let loc = NSEvent.mouseLocation
    let primaryHeight = NSScreen.screens.first?.frame.height ?? 1080
    outX.pointee = Int32(loc.x)
    outY.pointee = Int32(primaryHeight - loc.y)
}

@_cdecl("hg_mac_free_string")
public func hg_mac_free_string(_ ptr: UnsafeMutablePointer<CChar>?) {
    if let ptr = ptr {
        free(ptr)
    }
}
