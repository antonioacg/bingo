import GoogleCast

/// Conexão com o Chromecast. Com um código de registro (`CAST_APP` em build.sh) a TV abre a nossa página
/// `/tv` e recebe cada mudança direto daqui; sem ele, usa o receiver padrão, que só mostra imagens.
final class Caster: NSObject, GCKSessionManagerListener, GCKGenericChannelDelegate {
    static let shared = Caster()
    static let page = Bundle.main.object(forInfoDictionaryKey: "CastReceiver") as? String
    private let channel = GCKGenericChannel(namespace: "urn:x-cast:app.bingo")
    /// Estado ("none", "busy" ou "on") e nome da TV.
    var changed: ((String, String) -> Void)?

    static func start() {
        let options = GCKCastOptions(discoveryCriteria: GCKDiscoveryCriteria(applicationID: page ?? kGCKDefaultMediaReceiverApplicationID))
        // O volume da TV fica com o controle dela: a voz sai do iPhone.
        options.physicalVolumeButtonsWillControlDeviceVolume = false
        // Fora da tela o iOS congela o app e a ligação com a TV cai. A biblioteca a refaz na volta.
        options.suspendSessionsWhenBackgrounded = true
        // A busca começa em `pick`: sem isto ela espera um toque no botão do Google, que não usamos. Assim o
        // iPhone só pede acesso à rede local a quem vai mostrar o jogo na TV.
        options.startDiscoveryAfterFirstTapOnCastButton = false
        options.disableDiscoveryAutostart = true
        GCKCastContext.setSharedInstanceWith(options)
        GCKCastContext.sharedInstance().sessionManager.add(shared)
        shared.channel.delegate = shared
        // A resposta ao pedido de rede local devolve o foco ao app: a busca que começou sem ela não acha nada.
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { if GCKCastContext.sharedInstance().discoveryManager.discoveryActive { shared.search() } }
        }
    }

    /// Procura TVs, recomeçando do zero enquanto não achar nenhuma.
    private func search() {
        let discovery = GCKCastContext.sharedInstance().discoveryManager
        if discovery.discoveryActive, discovery.deviceCount == 0 { discovery.stopDiscovery() }
        discovery.startDiscovery()
    }

    func pick() {
        search()
        GCKCastContext.sharedInstance().presentCastDialog()
    }

    /// Para a nossa página. Se uma mensagem se perder, a próxima já traz o estado inteiro.
    func send(_ message: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        if !channel.sendTextMessage(String(decoding: data, as: UTF8.self), error: nil) { print("TV: não enviou") }
    }

    func show(_ url: URL) {
        guard let client = GCKCastContext.sharedInstance().sessionManager.currentCastSession?.remoteMediaClient else { return }
        let media = GCKMediaInformationBuilder(contentURL: url)
        media.contentType = "image/jpeg"
        media.streamType = .none
        media.metadata = GCKMediaMetadata(metadataType: .photo)
        client.loadMedia(media.build())
    }

    private func tell(_ state: String, _ session: GCKSession? = nil) { changed?(state, session?.device.friendlyName ?? "TV") }

    func sessionManager(_: GCKSessionManager, willStart session: GCKCastSession) { tell("busy", session) }
    func sessionManager(_: GCKSessionManager, didStart session: GCKCastSession) { ready(session) }
    func sessionManager(_: GCKSessionManager, didResumeCastSession session: GCKCastSession) { ready(session) }
    /// A nossa página só está pronta quando o canal com ela abre.
    private func ready(_ session: GCKCastSession) {
        if Self.page == nil { tell("on", session) } else if channel.isConnected { castChannelDidConnect(channel) } else { session.add(channel) }
    }
    func castChannelDidConnect(_: GCKGenericChannel) { tell("on", GCKCastContext.sharedInstance().sessionManager.currentCastSession) }
    func cast(_: GCKGenericChannel, didReceiveTextMessage _: String, withNamespace _: String) {}
    func sessionManager(_: GCKSessionManager, didSuspend session: GCKCastSession, with _: GCKConnectionSuspendReason) { tell("busy", session) }
    func sessionManager(_: GCKSessionManager, didEnd _: GCKCastSession, withError _: Error?) { tell("none") }
    func sessionManager(_: GCKSessionManager, didFailToStart _: GCKCastSession, withError _: Error) { tell("none") }
}
