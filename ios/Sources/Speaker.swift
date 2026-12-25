import AVFoundation

/// Toca os áudios de `web/voice`, em fila.
final class Speaker: NSObject, AVAudioPlayerDelegate {
    private var player: AVAudioPlayer?
    private var queue: [String] = []

    func say(_ name: String, now: Bool) {
        if now { queue = [] }
        if now || player?.isPlaying != true { play(name) } else { queue.append(name) }
    }

    func hush() {
        queue = []
        player?.stop()
        rest()
    }

    private func play(_ name: String) {
        player?.stop()
        guard let url = Bundle.main.url(forResource: name, withExtension: "mp3", subdirectory: "web/voice") else { return }
        player = try? AVAudioPlayer(contentsOf: url)
        player?.delegate = self
        try? AVAudioSession.sharedInstance().setActive(true)
        let playing = player?.play()
        #if DEBUG
        print("VOZ", name, playing ?? false)
        #endif
    }

    /// Devolve o volume à música de fundo.
    private func rest() { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }

    func audioPlayerDidFinishPlaying(_: AVAudioPlayer, successfully _: Bool) {
        queue.isEmpty ? rest() : play(queue.removeFirst())
    }
}
