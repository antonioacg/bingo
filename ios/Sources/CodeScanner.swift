import AVFoundation
import VisionKit

/// O leitor de QR Code do iPhone.
@MainActor
final class CodeScanner: NSObject, DataScannerViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
    private weak var screen: UIViewController?
    private var done: CheckedContinuation<String?, Never>?

    init(from screen: UIViewController) { self.screen = screen }

    func allowed() async -> Bool {
        guard DataScannerViewController.isSupported, await AVCaptureDevice.requestAccess(for: .video) else { return false }
        return DataScannerViewController.isAvailable
    }

    /// O texto do primeiro QR Code, ou `nil` se a pessoa fechar.
    func read() async -> String? {
        finish(nil)
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = self
        scanner.title = "Aponte para o QR Code"
        scanner.navigationItem.leftBarButtonItem = UIBarButtonItem(title: "Cancelar", primaryAction: UIAction { [weak self] _ in self?.finish(nil) })
        let page = UINavigationController(rootViewController: scanner)
        page.presentationController?.delegate = self
        return await withCheckedContinuation { done in
            self.done = done
            screen?.present(page, animated: true) { try? scanner.startScanning() }
        }
    }

    private func finish(_ text: String?) {
        guard let done else { return }
        self.done = nil
        screen?.dismiss(animated: true)
        done.resume(returning: text)
    }

    func dataScanner(_: DataScannerViewController, didAdd items: [RecognizedItem], allItems _: [RecognizedItem]) {
        for case .barcode(let code) in items { if let text = code.payloadStringValue { return finish(text) } }
    }
    func dataScanner(_: DataScannerViewController, becameUnavailableWithError _: DataScannerViewController.ScanningUnavailable) { finish(nil) }
    func presentationControllerDidDismiss(_: UIPresentationController) { finish(nil) }
}
