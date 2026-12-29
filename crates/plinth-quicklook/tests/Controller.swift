// Runs the actual extension controller + Rust library without installing a preview provider.
import Cocoa
import WebKit

@main
struct ControllerTest {
    @MainActor
    static func main() throws {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: dir) }
        let first = dir.appendingPathComponent("first.md")
        let next = dir.appendingPathComponent("second.markdown")
        try "# First".write(to: first, atomically: true, encoding: .utf8)
        let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
        let markdown = """
        ---
        title: Preview title
        private: hidden-marker
        ---

        # 第二篇

        - item
        - [x] task

        |Name|Value|
        |----|-----|
        |one|two|

        ~~~
        abc
        ~~~

        ![local](one.png)
        ![embedded](data:image/png;base64,\(pixel))
        ![remote](https://example.invalid/remote.jpg)

        ![](assets/logo%20file.png?private)

        <img src="one.png" alt="safe &lt; text" onerror="unsafe()" srcset="https://example.invalid/ping">

        %%draft-only%% ==Visible== $x^2$

        $$
        \\frac{1}{2}
        $$

        ~~~mermaid
        graph TD
          A --> B
        ~~~

        word[^id]

        [^id]: Footnote

        <script>document.title = "unsafe"</script>
        """
        try markdown.write(to: next, atomically: true, encoding: .utf8)
        try Data(base64Encoded: pixel)!.write(to: dir.appendingPathComponent("one.png"))
        next.withUnsafeFileSystemRepresentation { path in
            for chinese in [false, true] {
                guard let bytes = plinth_preview(path, chinese) else { fatalError("Missing preview") }
                defer { plinth_preview_free(bytes) }
                let page = String(cString: bytes)
                precondition(page.contains(chinese ? "部分本地图片" : "Some local images"))
            }
        }
        let controller = PreviewViewController()
        let web = controller.view as! WKWebView
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 760),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = web
        window.appearance = NSAppearance(named: .aqua)
        let responder = window.firstResponder
        precondition(!web.configuration.websiteDataStore.isPersistent)
        precondition(!web.configuration.defaultWebpagePreferences.allowsContentJavaScript)
        for scheme in ["https://example.invalid", "file://remotehost"] {
            var rejected = false
            controller.preparePreviewOfFile(at: URL(string: scheme + first.path)!) { error in
                precondition((error as? CocoaError)?.code == .fileReadUnsupportedScheme, "Remote URL accepted")
                rejected = true
            }
            wait { rejected }
        }
        var cancelled = 0
        var finished = 0
        for _ in 0..<8 {
            controller.preparePreviewOfFile(at: first) { error in
                precondition((error as? CocoaError)?.code == .userCancelled)
                cancelled += 1
            }
        }
        controller.preparePreviewOfFile(at: next) { error in
            precondition(error == nil, "Quick Look load failed: \(String(describing: error))")
            finished += 1
        }
        wait { finished > 0 }
        precondition(cancelled == 8 && finished == 1 && !web.isHidden)
        // Test-side DOM inspection does not enable scripts supplied by a document.
        var checked = false
        web.evaluateJavaScript("""
            getComputedStyle(document.body).backgroundColor === 'rgb(255, 255, 255)' &&
            document.querySelector(".title").textContent === 'Preview title' &&
            !document.body.textContent.includes("hidden-marker") &&
            document.querySelector(".footnote").textContent.includes("Footnote") &&
            document.querySelector("h1").textContent === '第二篇' &&
            document.querySelector("li").textContent === 'item' &&
            document.querySelector("li input[type=checkbox]").checked &&
            (!CSS.supports("selector(li:has(input))") ||
                getComputedStyle(document.querySelector("li input").closest("li")).listStyleType === 'none') &&
            document.querySelector("td").textContent === 'one' &&
            document.querySelector("pre code").textContent.trim() === 'abc' &&
            document.querySelector("meta[http-equiv='Content-Security-Policy']").content ===
                "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'" &&
            !document.querySelector("[src^=http], [href], script, object, iframe, form, [srcset], [onerror]") && document.title !== "unsafe" &&
            document.images.length === 4 && Array.from(document.images).every(image =>
                image.classList.contains("diagram") ? image.naturalWidth > 1 : image.naturalWidth === 1) &&
            !document.body.textContent.includes("draft-only") &&
            document.querySelector("mark").textContent === "Visible" &&
            document.querySelector("math msup") !== null &&
            document.querySelector("mfrac > :first-child").getBoundingClientRect().top <
                document.querySelector("mfrac > :last-child").getBoundingClientRect().top &&
            document.body.textContent.includes("safe < text") &&
            document.querySelectorAll("aside").length === 1 &&
            document.querySelector(".missing").textContent.includes("remote") &&
            document.body.textContent.includes("logo file.png") && !document.body.textContent.includes("?private")
        """) { result, error in
            precondition(error == nil && result as? Bool == true, "Unexpected DOM: \(String(describing: error))")
            checked = true
        }
        wait { checked }
        var failed = 0
        controller.preparePreviewOfFile(at: dir.appendingPathComponent("missing.md")) { error in
            precondition(error != nil)
            failed += 1
        }
        wait { failed > 0 }
        precondition(failed == 1 && web.isHidden)
        window.appearance = NSAppearance(named: .darkAqua)
        controller.preparePreviewOfFile(at: first) { error in
            precondition(error == nil)
            finished += 1
        }
        wait { finished == 2 }
        precondition(!web.isHidden && window.firstResponder === responder && web.window === window)
        checked = false
        web.evaluateJavaScript("getComputedStyle(document.body).backgroundColor") { result, error in
            precondition(error == nil && result as? String == "rgb(30, 31, 34)", "Dark appearance failed")
            checked = true
        }
        wait { checked }
        print("Quick Look controller passed: rapid switching, WebKit DOM, light and dark appearance, keyboard focus, images, failed read and recovery")
    }

    @MainActor
    private static func wait(_ ready: () -> Bool) {
        let end = Date().addingTimeInterval(25)
        while !ready() && Date() < end {
            RunLoop.main.run(until: Date().addingTimeInterval(0.03))
        }
        precondition(ready(), "Quick Look completion timed out")
    }
}
