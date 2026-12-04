// capture.swift -- an Office application's windows captured with ScreenCaptureKit, for the
// PowerPoint and Word oracles (window_capture.py builds it; each oracle runs it under its own
// lock: powerpoint/oracle.py's and word/oracle.py's Session.capture_window).
//
// usage: capture <out-prefix> <width-pt> <height-pt> <bundle-id>
//   For every window of the application <bundle-id> (com.microsoft.Powerpoint,
//   com.microsoft.Word) that has a title or is at least 200 x 200 pt, writes
//   <out-prefix>-w<windowID>.png: the window at <width-pt> x <height-pt> points (its bounds as
//   AppleScript gives them) times the display's pointPixelScale, and prints one line
//   "RESULT {json}" for it. Exits 1 where ScreenCaptureKit lists no display (the display is
//   asleep: the oracle keeps it awake with caffeinate; a locked screen with the display awake
//   works), 2 on bad arguments, 3 when its 60 s watchdog fires.
// Never asks for Screen Recording permission.
import AppKit
import CoreGraphics
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

let args = CommandLine.arguments
guard args.count == 5, let widthPt = Double(args[2]), let heightPt = Double(args[3]) else {
    print("usage: capture <out-prefix> <width-pt> <height-pt> <bundle-id>")
    exit(2)
}
let prefix = args[1]
let bundleID = args[4]

DispatchQueue.global().asyncAfter(deadline: .now() + 60) {
    print("WATCHDOG: 60 s elapsed")
    fflush(stdout)
    exit(3)
}

_ = NSApplication.shared  // initialises the CoreGraphics session

func writePNG(_ image: CGImage, _ path: String) -> Bool {
    let url = URL(fileURLWithPath: path) as CFURL
    guard let dest = CGImageDestinationCreateWithURL(url, UTType.png.identifier as CFString, 1, nil) else {
        return false
    }
    CGImageDestinationAddImage(dest, image, nil)
    return CGImageDestinationFinalize(dest)
}

func result(_ fields: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys]),
       let line = String(data: data, encoding: .utf8) {
        print("RESULT " + line)
    }
    fflush(stdout)
}

let content: SCShareableContent
do {
    content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
} catch {
    print("SCShareableContent failed: \(error)")
    exit(1)
}
print("displays=\(content.displays.count) windows=\(content.windows.count)")
if content.displays.isEmpty {
    print("no display: is the display asleep?")
    exit(1)
}

let windows = content.windows.filter {
    $0.owningApplication?.bundleIdentifier == bundleID
        && (!($0.title ?? "").isEmpty || ($0.frame.width >= 200 && $0.frame.height >= 200))
}
for window in windows {
    let filter = SCContentFilter(desktopIndependentWindow: window)
    let scale = Double(filter.pointPixelScale)
    let config = SCStreamConfiguration()
    config.width = Int((widthPt * scale).rounded())
    config.height = Int((heightPt * scale).rounded())
    config.showsCursor = false
    config.ignoreShadowsSingleWindow = true
    let path = "\(prefix)-w\(window.windowID).png"
    var fields: [String: Any] = ["window": Int(window.windowID), "title": window.title ?? "",
                                 "frame": "\(window.frame)", "scale": scale, "path": path]
    do {
        let image: CGImage = try await withCheckedThrowingContinuation { done in
            SCScreenshotManager.captureImage(contentFilter: filter, configuration: config) { image, error in
                if let image {
                    done.resume(returning: image)
                } else {
                    done.resume(throwing: error ?? NSError(domain: "capture", code: -1))
                }
            }
        }
        fields["ok"] = writePNG(image, path)
        fields["width"] = image.width
        fields["height"] = image.height
    } catch {
        fields["ok"] = false
        fields["error"] = "\(error)"
    }
    result(fields)
}
exit(0)
