import GoogleCast

/// Conexão com o Chromecast pelo receiver padrão, que é gratuito.
final class Caster: NSObject, GCKSessionManagerListener {
    static let shared = Caster()
    /// Estado ("none", "busy" ou "on") e nome da TV.
    var changed: ((String, String) -> Void)?

    static func start() {
        let options = GCKCastOptions(discoveryCriteria: GCKDiscoveryCriteria(applicationID: kGCKDefaultMediaReceiverApplicationID))
        // O volume da TV fica com o controle dela: a voz sai do iPhone.
        options.physicalVolumeButtonsWillControlDeviceVolume = false
        // A imagem é servida pelo app, então a transmissão continua quando ele volta do segundo plano.
        options.suspendSessionsWhenBackgrounded = false
        GCKCastContext.setSharedInstanceWith(options)
        GCKCastContext.sharedInstance().sessionManager.add(shared)
    }

    func pick() { GCKCastContext.sharedInstance().presentCastDialog() }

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
    func sessionManager(_: GCKSessionManager, didStart session: GCKCastSession) { tell("on", session) }
    func sessionManager(_: GCKSessionManager, didResumeCastSession session: GCKCastSession) { tell("on", session) }
    func sessionManager(_: GCKSessionManager, didEnd _: GCKCastSession, withError _: Error?) { tell("none") }
    func sessionManager(_: GCKSessionManager, didFailToStart _: GCKCastSession, withError _: Error) { tell("none") }
}
