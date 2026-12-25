import AVFoundation
import UIKit

@main
final class App: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(_ app: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        // "playback": a voz sai mesmo com o botão de silencioso; "duckOthers" abaixa a música só enquanto fala.
        try? AVAudioSession.sharedInstance().setCategory(.playback, options: .duckOthers)
        app.isIdleTimerDisabled = true
        Caster.start()
        window = UIWindow(frame: UIScreen.main.bounds)
        window?.rootViewController = HostController()
        window?.makeKeyAndVisible()
        return true
    }
}
