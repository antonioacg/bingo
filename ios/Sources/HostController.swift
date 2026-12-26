import UIKit
import WebKit

/// A tela do app: a página inicial de `web/` e a ponte para o que só o aparelho faz.
final class HostController: UIViewController, WKScriptMessageHandlerWithReply, WKNavigationDelegate {
    private var web: WKWebView!
    private let speaker = Speaker()
    private lazy var sockets = Sockets { [weak self] id, text in self?.tell(["socket": ["id": id, "d": text as Any? ?? NSNull()]]) }
    private lazy var camera = CardCamera(from: self)
    private lazy var scanner = CodeScanner(from: self)
    private var watching: NSKeyValueObservation?
    private var recovered = Date.distantPast

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        let config = Pages.configuration()
        config.userContentController.addScriptMessageHandler(self, contentWorld: .page, name: "bingo")
        web = WKWebView(frame: view.bounds, configuration: config)
        web.navigationDelegate = self
        web.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.isOpaque = false
        web.backgroundColor = UIColor(red: 0.063, green: 0.141, blue: 0.243, alpha: 1)
        view.backgroundColor = web.backgroundColor
        view.addSubview(web)
        #if DEBUG
        web.isInspectable = true
        rehearse()
        #endif
        Caster.shared.changed = { [weak self] now in self?.tell(["cast": now]) }
        web.load(URLRequest(url: Place.last))
        watching = web.observe(\.url) { web, _ in MainActor.assumeIsolated { Place.save(web.url) } }
        NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { Place.save(self?.web.url) }
        }
    }

    func webView(_: WKWebView, didCommit _: WKNavigation!) { sockets.reset() }

    /// O iOS pode encerrar só a página, com o app aberto: a tela ficaria vazia. Se ela cair logo de novo, vai para o início.
    func webViewWebContentProcessDidTerminate(_: WKWebView) {
        web.load(URLRequest(url: recovered.timeIntervalSinceNow < -10 ? Place.last : Place.home))
        recovered = .now
    }

    #if DEBUG
    /// Só no simulador: roda o roteiro de `BINGO_JS` na página e escreve o que ele devolver.
    private func rehearse() {
        guard let script = ProcessInfo.processInfo.environment["BINGO_JS"] else { return }
        Task {
            try? await Task.sleep(for: .seconds(2))
            do { print("ROTEIRO", try await web.callAsyncJavaScript(script, contentWorld: .page) ?? "") }
            catch { print("ROTEIRO ERRO", (error as NSError).userInfo) }
        }
    }
    #endif

    private func tell(_ event: [String: Any]) {
        web.callAsyncJavaScript("window.native?.(event)", arguments: ["event": event], in: nil, in: .page)
    }

    func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) async -> (Any?, String?) {
        guard let body = message.body as? [String: Any], let cmd = body["cmd"] as? String else { return (nil, "mensagem inválida") }
        switch cmd {
        case "server": return (Bundle.main.object(forInfoDictionaryKey: "BingoServer") as? String ?? "", nil)
        case "load": return (Store.load(body["key"] as? String ?? "") ?? NSNull(), nil)
        case "save": Store.save(body["key"] as? String ?? "", body["value"] as? String ?? "")
        case "socket": sockets.open(body["id"] as? Int ?? 0, body["url"] as? String ?? "", token: body["token"] as? String ?? "")
        case "socket_send": sockets.send(body["id"] as? Int ?? 0, body["d"] as? String ?? "")
        case "socket_close": sockets.close(body["id"] as? Int ?? 0)
        case "say": speaker.say(body["name"] as? String ?? "", now: body["now"] as? Bool ?? false)
        case "hush": speaker.hush()
        case "cast": Caster.shared.pick()
        case "casting": return (Caster.shared.now, nil)
        case "tv": Caster.shared.send(["view": body["view"] ?? NSNull(), "invite": body["invite"] ?? NSNull()])
        case "scan":
            guard await scanner.allowed() else { return (nil, "sem acesso à câmera") }
            return (await scanner.read() ?? NSNull(), nil)
        case "photo":
            guard let image = await camera.take() else { return (NSNull(), nil) }
            return (await Task.detached { CardReader.read(image) }.value, nil)
        case "share": present(UIActivityViewController(activityItems: [body["text"] as? String ?? ""], applicationActivities: nil), animated: true)
        case "print":
            let printer = UIPrintInteractionController.shared
            printer.printFormatter = web.viewPrintFormatter()
            printer.present(animated: true)
        default: return (nil, "comando desconhecido: \(cmd)")
        }
        return (NSNull(), nil)
    }
}

/// Onde a pessoa estava, para o app reabrir na partida e não no início. Sair da sala leva ao início, que também é um lugar.
enum Place {
    static let home = URL(string: "bingo://app/")!
    static var last: URL {
        guard let at = UserDefaults.standard.object(forKey: "at") as? Date, at.timeIntervalSinceNow > -12 * 3600 else { return home }
        return UserDefaults.standard.url(forKey: "place") ?? home
    }
    static func save(_ url: URL?) {
        guard let url, url.scheme == home.scheme else { return }
        UserDefaults.standard.set(url, forKey: "place")
        UserDefaults.standard.set(Date.now, forKey: "at")
    }
}

/// Guarda a sala e as preferências em arquivos do app.
enum Store {
    private static func file(_ key: String) -> URL {
        let dir = URL.applicationSupportDirectory
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent(key.filter { $0.isLetter || $0.isNumber } + ".json")
    }
    static func load(_ key: String) -> String? { try? String(contentsOf: file(key), encoding: .utf8) }
    static func save(_ key: String, _ value: String) { try? Data(value.utf8).write(to: file(key), options: .atomic) }
}
