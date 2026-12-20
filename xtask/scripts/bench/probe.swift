import AppKit
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import ScreenCaptureKit

struct PixelStats {
    let nonBgRatio: Double
    let mad: Double
}

struct FrameSample {
    let width: Int
    let height: Int
    let rgba: [UInt8]
}

func downsampleCenter70(_ image: CGImage, targetWidth: Int = 480, targetHeight: Int = 360) -> FrameSample? {
    let w = image.width
    let h = image.height
    guard w > 20, h > 20 else { return nil }

    let cropX = Int(Double(w) * 0.15)
    let cropY = Int(Double(h) * 0.15)
    let cropW = max(1, Int(Double(w) * 0.70))
    let cropH = max(1, Int(Double(h) * 0.70))
    guard let cropped = image.cropping(to: CGRect(x: cropX, y: cropY, width: cropW, height: cropH)) else {
        return nil
    }

    var rgba = [UInt8](repeating: 0, count: targetWidth * targetHeight * 4)
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    let ok = rgba.withUnsafeMutableBytes { ptr -> Bool in
        guard let ctx = CGContext(
            data: ptr.baseAddress,
            width: targetWidth,
            height: targetHeight,
            bitsPerComponent: 8,
            bytesPerRow: targetWidth * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        ) else { return false }
        ctx.interpolationQuality = .low
        ctx.draw(cropped, in: CGRect(x: 0, y: 0, width: targetWidth, height: targetHeight))
        return true
    }
    guard ok else { return nil }
    return FrameSample(width: targetWidth, height: targetHeight, rgba: rgba)
}

func computeStats(current: FrameSample, previous: FrameSample?) -> PixelStats {
    let totalPixels = current.width * current.height
    guard totalPixels > 0 else { return PixelStats(nonBgRatio: 0, mad: 0) }

    let buf = current.rgba
    let bgR = Int(buf[0])
    let bgG = Int(buf[1])
    let bgB = Int(buf[2])

    var nonBgCount = 0
    var diffSum = 0

    if let prev = previous, prev.rgba.count == buf.count {
        let pbuf = prev.rgba
        var idx = 0
        while idx < buf.count {
            let r = Int(buf[idx])
            let g = Int(buf[idx + 1])
            let b = Int(buf[idx + 2])
            if abs(r - bgR) + abs(g - bgG) + abs(b - bgB) > 12 {
                nonBgCount += 1
            }
            diffSum += abs(r - Int(pbuf[idx])) + abs(g - Int(pbuf[idx + 1])) + abs(b - Int(pbuf[idx + 2]))
            idx += 4
        }
        let nonBgRatio = Double(nonBgCount) / Double(totalPixels)
        let mad = Double(diffSum) / Double(totalPixels * 3)
        return PixelStats(nonBgRatio: nonBgRatio, mad: mad)
    } else {
        var idx = 0
        while idx < buf.count {
            let r = Int(buf[idx])
            let g = Int(buf[idx + 1])
            let b = Int(buf[idx + 2])
            if abs(r - bgR) + abs(g - bgG) + abs(b - bgB) > 12 {
                nonBgCount += 1
            }
            idx += 4
        }
        let nonBgRatio = Double(nonBgCount) / Double(totalPixels)
        return PixelStats(nonBgRatio: nonBgRatio, mad: 255.0)
    }
}

struct WindowCandidate {
    let windowID: CGWindowID
    let width: Double
    let height: Double
    let title: String
}

func findOnScreenWindow(pid: pid_t, titleContains: String? = nil) -> WindowCandidate? {
    let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
    var best: WindowCandidate?
    for w in list {
        guard let ownerPid = w[kCGWindowOwnerPID as String] as? pid_t, ownerPid == pid else { continue }
        let layer = w[kCGWindowLayer as String] as? Int ?? -1
        guard layer == 0 else { continue }
        let alpha = (w[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1.0
        guard alpha > 0.05 else { continue }
        let bounds = w[kCGWindowBounds as String] as? [String: Any]
        let width = (bounds?["Width"] as? NSNumber)?.doubleValue ?? 0
        let height = (bounds?["Height"] as? NSNumber)?.doubleValue ?? 0
        guard width >= 600, height >= 500 else { continue }
        let wid = w[kCGWindowNumber as String] as? UInt32 ?? 0
        let title = w[kCGWindowName as String] as? String ?? ""
        if let sub = titleContains, !sub.isEmpty, !title.localizedCaseInsensitiveContains(sub) {
            continue
        }
        if best == nil || (width * height) > (best!.width * best!.height) {
            best = WindowCandidate(windowID: wid, width: width, height: height, title: title)
        }
    }
    return best
}

func findSCWindow(pid: pid_t, windowID: CGWindowID?) async throws -> SCWindow? {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    if let wid = windowID, let match = content.windows.first(where: { $0.windowID == wid }) {
        return match
    }
    return content.windows
        .filter { $0.owningApplication?.processID == pid && $0.windowLayer == 0 && $0.frame.width >= 600 && $0.frame.height >= 500 }
        .max(by: { ($0.frame.width * $0.frame.height) < ($1.frame.width * $1.frame.height) })
}

func captureWindow(_ win: SCWindow) async throws -> CGImage {
    let filter = SCContentFilter(desktopIndependentWindow: win)
    let cfg = SCStreamConfiguration()
    cfg.width = max(1, Int(win.frame.width))
    cfg.height = max(1, Int(win.frame.height))
    cfg.showsCursor = false
    return try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
}

func printJSON(_ obj: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
       let s = String(data: data, encoding: .utf8) {
        print(s)
    }
}

func runWaitRender(pid: pid_t, timeoutSec: Double, titleContains: String?) async -> Int32 {
    let start = CFAbsoluteTimeGetCurrent()
    let deadline = start + timeoutSec

    // Warm up SCShareableContent? Wait until window exists first so we don't pay warm-up cost before window_ms.
    var candidate: WindowCandidate?
    var windowMs: Double?
    while CFAbsoluteTimeGetCurrent() < deadline {
        if let c = findOnScreenWindow(pid: pid, titleContains: titleContains) {
            candidate = c
            windowMs = (CFAbsoluteTimeGetCurrent() - start) * 1000.0
            break
        }
        try? await Task.sleep(nanoseconds: 10_000_000) // 10ms
    }

    guard let winCand = candidate, let winMs = windowMs else {
        printJSON([
            "error": "timeout waiting for window",
            "pid": Int(pid),
            "timed_out": true
        ])
        return 1
    }

    var scWin: SCWindow?
    while CFAbsoluteTimeGetCurrent() < deadline {
        if let w = try? await findSCWindow(pid: pid, windowID: winCand.windowID) {
            scWin = w
            break
        }
        try? await Task.sleep(nanoseconds: 16_000_000)
    }

    guard let targetWin = scWin else {
        printJSON([
            "error": "SCWindow not found",
            "window_id": Int(winCand.windowID),
            "window_ms": winMs,
            "timed_out": true
        ])
        return 1
    }

    var prevFrame: FrameSample?
    var firstPaintMs: Double?
    var candidateStableMs: Double?
    var lastUnstableOrStartMs: Double?
    var stableMs: Double?
    var lastNonBgRatio: Double = 0
    var frameCount = 0

    while CFAbsoluteTimeGetCurrent() < deadline {
        let frameStart = CFAbsoluteTimeGetCurrent()
        if let img = try? await captureWindow(targetWin),
           let sample = downsampleCenter70(img) {
            let nowMs = (CFAbsoluteTimeGetCurrent() - start) * 1000.0
            frameCount += 1
            let stats = computeStats(current: sample, previous: prevFrame)
            lastNonBgRatio = stats.nonBgRatio

            if firstPaintMs == nil && stats.nonBgRatio > 0.005 {
                firstPaintMs = nowMs
                candidateStableMs = nowMs
                lastUnstableOrStartMs = nowMs
            } else if firstPaintMs != nil {
                if stats.mad >= 0.5 {
                    candidateStableMs = nowMs
                    lastUnstableOrStartMs = nowMs
                } else if let cand = candidateStableMs, let base = lastUnstableOrStartMs {
                    if (nowMs - base) >= 300.0 {
                        stableMs = cand
                        break
                    }
                }
            }
            prevFrame = sample
        }
        let elapsed = CFAbsoluteTimeGetCurrent() - frameStart
        let sleepSec = 0.016 - elapsed
        if sleepSec > 0.001 {
            try? await Task.sleep(nanoseconds: UInt64(sleepSec * 1_000_000_000))
        }
    }

    var result: [String: Any] = [
        "window_id": Int(targetWin.windowID),
        "window_title": targetWin.title ?? winCand.title,
        "width": targetWin.frame.width,
        "height": targetWin.frame.height,
        "window_ms": (winMs * 10.0).rounded() / 10.0,
        "frames_captured": frameCount,
        "last_non_bg_ratio": (lastNonBgRatio * 10000.0).rounded() / 10000.0,
        "timed_out": stableMs == nil
    ]
    if let fp = firstPaintMs {
        result["first_paint_ms"] = (fp * 10.0).rounded() / 10.0
    } else {
        result["first_paint_ms"] = NSNull()
    }
    if let st = stableMs {
        result["stable_ms"] = (st * 10.0).rounded() / 10.0
    } else {
        result["stable_ms"] = NSNull()
    }
    printJSON(result)
    return 0
}

final class ScrollStreamObserver: NSObject, SCStreamOutput {
    private let lock = NSLock()
    private var prevBytes: [UInt8]?
    private let startTime: CFAbsoluteTime
    var framesReceived: Int = 0
    var updateTimesMs: [Double] = []

    init(startTime: CFAbsoluteTime) {
        self.startTime = startTime
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen else { return }
        guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let statusRaw = attachments.first?[.status] as? Int,
              let status = SCFrameStatus(rawValue: statusRaw),
              status == .complete else {
            return
        }
        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }

        guard let base = CVPixelBufferGetBaseAddress(pixelBuffer) else { return }
        let width = CVPixelBufferGetWidth(pixelBuffer)
        let height = CVPixelBufferGetHeight(pixelBuffer)
        let bytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer)
        guard width > 20, height > 20 else { return }

        let x0 = Int(Double(width) * 0.15)
        let x1 = Int(Double(width) * 0.85)
        let y0 = Int(Double(height) * 0.15)
        let y1 = Int(Double(height) * 0.85)
        let roiW = max(1, x1 - x0)
        let roiH = max(1, y1 - y0)
        let sampleCount = roiW * roiH

        var current = [UInt8](repeating: 0, count: sampleCount * 3)
        let src = base.assumingMemoryBound(to: UInt8.self)
        var outIdx = 0
        for y in y0..<y1 {
            let rowPtr = src + y * bytesPerRow
            for x in x0..<x1 {
                let px = x * 4
                current[outIdx] = rowPtr[px]
                current[outIdx + 1] = rowPtr[px + 1]
                current[outIdx + 2] = rowPtr[px + 2]
                outIdx += 3
            }
        }

        let nowMs = (CFAbsoluteTimeGetCurrent() - startTime) * 1000.0
        lock.lock()
        framesReceived += 1
        if let prev = prevBytes, prev.count == current.count {
            var diffSum = 0
            for i in 0..<current.count {
                diffSum += abs(Int(current[i]) - Int(prev[i]))
            }
            let mad = Double(diffSum) / Double(current.count)
            if mad > 0.5 {
                updateTimesMs.append(nowMs)
            }
        }
        prevBytes = current
        lock.unlock()
    }

    func snapshot() -> (frames: Int, updates: [Double]) {
        lock.lock()
        defer { lock.unlock() }
        return (framesReceived, updateTimesMs)
    }
}

func runScrollBench(pid: pid_t, windowID: CGWindowID?, durationSec: Double, wheelDelta: Int32) async -> Int32 {
    await MainActor.run {
        if let app = NSRunningApplication(processIdentifier: pid) {
            _ = app.activate(options: [.activateAllWindows])
        }
    }
    try? await Task.sleep(nanoseconds: 250_000_000)

    guard let targetWin = try? await findSCWindow(pid: pid, windowID: windowID) else {
        printJSON(["error": "SCWindow not found for scroll-bench", "pid": Int(pid)])
        return 1
    }

    let center = CGPoint(
        x: targetWin.frame.origin.x + targetWin.frame.width * 0.5,
        y: targetWin.frame.origin.y + targetWin.frame.height * 0.5
    )

    CGWarpMouseCursorPosition(center)
    if let moveEv = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: center, mouseButton: .left) {
        moveEv.post(tap: .cghidEventTap)
    }
    try? await Task.sleep(nanoseconds: 100_000_000)

    let start = CFAbsoluteTimeGetCurrent()
    let observer = ScrollStreamObserver(startTime: start)
    let filter = SCContentFilter(desktopIndependentWindow: targetWin)
    let cfg = SCStreamConfiguration()
    cfg.width = 480
    cfg.height = 360
    cfg.pixelFormat = kCVPixelFormatType_32BGRA
    cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
    cfg.queueDepth = 4
    cfg.showsCursor = false

    let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
    let captureQueue = DispatchQueue(label: "plinth.bench.capture", qos: .userInteractive)
    do {
        try stream.addStreamOutput(observer, type: .screen, sampleHandlerQueue: captureQueue)
        try await stream.startCapture()
    } catch {
        printJSON(["error": "SCStream start failed: \(error)", "pid": Int(pid)])
        return 1
    }

    let stopFlag = UnsafeMutablePointer<Bool>.allocate(capacity: 1)
    stopFlag.initialize(to: false)
    defer { stopFlag.deallocate() }

    let scrollQueue = DispatchQueue(label: "plinth.bench.scroll", qos: .userInteractive)
    var sentEvents = 0
    let timer = DispatchSource.makeTimerSource(queue: scrollQueue)
    timer.schedule(deadline: .now(), repeating: .nanoseconds(16_666_667))
    timer.setEventHandler {
        if stopFlag.pointee { return }
        if let ev = CGEvent(
            scrollWheelEvent2Source: nil,
            units: .pixel,
            wheelCount: 1,
            wheel1: wheelDelta,
            wheel2: 0,
            wheel3: 0
        ) {
            ev.location = center
            ev.post(tap: .cghidEventTap)
            sentEvents += 1
        }
    }
    timer.resume()

    try? await Task.sleep(nanoseconds: UInt64(durationSec * 1_000_000_000))
    stopFlag.pointee = true
    timer.cancel()
    try? await stream.stopCapture()

    let actualDuration = max(0.001, CFAbsoluteTimeGetCurrent() - start)
    let snap = observer.snapshot()
    let updateTimesMs = snap.updates
    var gaps: [Double] = []
    if updateTimesMs.count >= 2 {
        for i in 1..<updateTimesMs.count {
            gaps.append(updateTimesMs[i] - updateTimesMs[i - 1])
        }
    }
    gaps.sort()
    let p95Gap: Double = {
        guard !gaps.isEmpty else { return 0 }
        let idx = min(gaps.count - 1, Int(Double(gaps.count - 1) * 0.95))
        return gaps[idx]
    }()
    let maxStall = gaps.last ?? 0
    let visualFps = Double(updateTimesMs.count) / actualDuration

    printJSON([
        "window_id": Int(targetWin.windowID),
        "duration_s": (actualDuration * 100.0).rounded() / 100.0,
        "scroll_events_sent": sentEvents,
        "frames_captured": snap.frames,
        "visual_updates": updateTimesMs.count,
        "visual_fps": (visualFps * 10.0).rounded() / 10.0,
        "p95_frame_gap_ms": (p95Gap * 10.0).rounded() / 10.0,
        "max_stall_ms": (maxStall * 10.0).rounded() / 10.0
    ])
    return 0
}

@main
struct ProbeCLI {
    static func main() async {
        _ = await MainActor.run {
            let app = NSApplication.shared
            app.setActivationPolicy(.prohibited)
            return app
        }

        let args = CommandLine.arguments
        guard args.count >= 2 else {
            fputs("Usage: probe <wait-render|scroll-bench> ...\n", stderr)
            exit(2)
        }

        let cmd = args[1]
        var pid: pid_t = 0
        var timeout: Double = 15.0
        var duration: Double = 3.0
        var windowID: CGWindowID?
        var wheelDelta: Int32 = -120
        var titleContains: String?

        var i = 2
        while i < args.count {
            switch args[i] {
            case "--pid":
                i += 1
                if i < args.count { pid = pid_t(Int32(args[i]) ?? 0) }
            case "--timeout":
                i += 1
                if i < args.count { timeout = Double(args[i]) ?? 15.0 }
            case "--duration":
                i += 1
                if i < args.count { duration = Double(args[i]) ?? 3.0 }
            case "--window-id":
                i += 1
                if i < args.count, let v = UInt32(args[i]) { windowID = v }
            case "--wheel-delta":
                i += 1
                if i < args.count, let v = Int32(args[i]) { wheelDelta = v }
            case "--title-contains":
                i += 1
                if i < args.count { titleContains = args[i] }
            default:
                break
            }
            i += 1
        }

        guard pid > 0 else {
            fputs("Missing or invalid --pid\n", stderr)
            exit(2)
        }

        let code: Int32
        if cmd == "wait-render" {
            code = await runWaitRender(pid: pid, timeoutSec: timeout, titleContains: titleContains)
        } else if cmd == "scroll-bench" {
            code = await runScrollBench(pid: pid, windowID: windowID, durationSec: duration, wheelDelta: wheelDelta)
        } else {
            fputs("Unknown subcommand: \(cmd)\n", stderr)
            code = 2
        }
        exit(code)
    }
}
