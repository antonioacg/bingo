import UIKit
import WebKit

/// Desenha o painel em 1280x720 atrás da tela e manda a imagem para a TV.
/// O receiver padrão do Cast só mostra mídia, mas não precisa de registro pago.
@MainActor
final class TVPanel: NSObject, WKNavigationDelegate {
    private let web: WKWebView
    private let server = ImageServer()
    private var latest: [String: Any]?
    private var busy = true

    init(in screen: UIView) {
        web = WKWebView(frame: CGRect(x: 0, y: 0, width: 1280, height: 720), configuration: Pages.configuration())
        super.init()
        web.navigationDelegate = self
        web.isUserInteractionEnabled = false
        web.scrollView.contentInsetAdjustmentBehavior = .never
        screen.insertSubview(web, at: 0)
        web.load(URLRequest(url: URL(string: "bingo://app/tv.html?image")!))
    }

    func webView(_: WKWebView, didFinish _: WKNavigation!) {
        busy = false
        next()
    }

    /// Conexão nova com a TV: desenha mesmo que nada tenha mudado.
    func reset() { server.image = nil }

    func show(_ view: Any, invite: String?) {
        latest = ["view": view, "invite": invite ?? NSNull()]
        next()
    }

    /// Um desenho por vez; se o jogo andar no meio, só o estado mais novo é desenhado.
    private func next() {
        guard !busy, let args = latest else { return }
        latest = nil
        busy = true
        Task {
            defer { busy = false; next() }
            // Espera o módulo da página carregar e, depois, um quadro para o desenho aparecer.
            let script = """
            while (!window.show) await new Promise((ok) => setTimeout(ok, 50));
            const changed = window.show(view, invite);
            await document.fonts.ready;
            return changed;
            """
            #if DEBUG
            print("TV desenhando")
            #endif
            let changed = try? await web.callAsyncJavaScript(script, arguments: args, in: nil, contentWorld: .page) as? Bool
            guard changed == true || server.image == nil else { return }
            let config = WKSnapshotConfiguration()
            config.snapshotWidth = NSNumber(value: 1280 / Double(web.traitCollection.displayScale))
            guard let shot = try? await web.takeSnapshot(configuration: config), let jpeg = shot.jpegData(compressionQuality: 0.85) else { return print("TV: sem imagem") }
            server.image = jpeg
            guard let url = await server.url() else { return print("TV: sem endereço na rede") }
            #if DEBUG
            print("TV", url, shot.size, shot.scale)
            #endif
            Caster.shared.show(url)
        }
    }
}
