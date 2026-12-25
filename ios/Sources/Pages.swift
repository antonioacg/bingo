import WebKit

/// Entrega as páginas de `web/` à WebView em `bingo://app/…`.
final class Pages: NSObject, WKURLSchemeHandler {
    static let types = ["html": "text/html; charset=utf-8", "js": "text/javascript", "css": "text/css", "wasm": "application/wasm", "svg": "image/svg+xml"]

    static func configuration() -> WKWebViewConfiguration {
        let config = WKWebViewConfiguration()
        config.setURLSchemeHandler(Pages(), forURLScheme: "bingo")
        return config
    }

    func webView(_: WKWebView, start task: WKURLSchemeTask) {
        let url = task.request.url!
        let file = Bundle.main.bundleURL.appendingPathComponent("web" + (url.path.count > 1 ? url.path : "/index.html"))
        let data = try? Data(contentsOf: file)
        let headers = ["Content-Type": Self.types[file.pathExtension] ?? "application/octet-stream", "Content-Length": "\(data?.count ?? 0)"]
        task.didReceive(HTTPURLResponse(url: url, statusCode: data == nil ? 404 : 200, httpVersion: "HTTP/1.1", headerFields: headers)!)
        task.didReceive(data ?? Data())
        task.didFinish()
    }

    func webView(_: WKWebView, stop _: WKURLSchemeTask) {}
}
