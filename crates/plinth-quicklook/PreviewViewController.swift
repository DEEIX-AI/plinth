import Cocoa
import Quartz
import WebKit

// Quick Look may reuse one controller while Finder moves through a list. Keep
// at most one active render and discard completions for superseded requests.
@objc(PreviewViewController)
final class PreviewViewController: NSViewController, QLPreviewingController, WKNavigationDelegate {
    private let renders: OperationQueue = {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        queue.qualityOfService = .userInitiated
        return queue
    }()
    private var request: UUID?
    private var pending: ((Error?) -> Void)?
    private var navigation: WKNavigation?
    private var web: WKWebView { view as! WKWebView }

    override func loadView() {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        let browser = WKWebView(frame: .zero, configuration: configuration)
        browser.navigationDelegate = self
        view = browser
        preferredContentSize = NSSize(width: 720, height: 820)
    }

    func preparePreviewOfFile(at url: URL, completionHandler handler: @escaping (Error?) -> Void) {
        renders.cancelAllOperations()
        web.isHidden = true
        navigation = nil
        web.stopLoading()
        let old = pending
        let id = UUID()
        request = id
        pending = handler
        old?(CocoaError(.userCancelled))
        guard request == id else { return }
        let host = url.host?.lowercased() ?? ""
        guard url.isFileURL, host.isEmpty || host == "localhost" else {
            return finish(CocoaError(.fileReadUnsupportedScheme))
        }
        renders.addOperation { [weak self] in
            let html = url.withUnsafeFileSystemRepresentation { path -> String? in
                let chinese = Locale.preferredLanguages.first?.hasPrefix("zh") == true
                guard let bytes = plinth_preview(path, chinese) else { return nil }
                defer { plinth_preview_free(bytes) }
                return String(validatingUTF8: bytes)
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.request == id else { return }
                guard let html else { return self.finish(CocoaError(.fileReadUnknown)) }
                self.navigation = self.web.loadHTMLString(html, baseURL: nil)
                if self.navigation == nil { self.finish(CocoaError(.fileReadUnknown)) }
            }
        }
    }

    private func finish(_ error: Error?) {
        let completion = pending
        pending = nil
        navigation = nil
        request = nil
        web.isHidden = error != nil
        completion?(error)
    }

    // Do not make the web view first responder. Finder owns arrows, Space and Esc.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let initial = navigation != nil && action.navigationType == .other
            && action.targetFrame?.isMainFrame == true
            && action.request.url?.absoluteString == "about:blank"
        decisionHandler(initial ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish item: WKNavigation!) {
        if let item, item === navigation { finish(nil) }
    }

    func webView(_ webView: WKWebView, didFail item: WKNavigation!, withError error: Error) {
        if let item, item === navigation { finish(error) }
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation item: WKNavigation!, withError error: Error) {
        if let item, item === navigation { finish(error) }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        if navigation != nil { finish(CocoaError(.fileReadUnknown)) }
    }
}
