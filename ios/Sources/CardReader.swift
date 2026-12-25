import CoreImage
import Vision

/// Lê os textos de uma foto. Quem monta a cartela é o motor (`core/src/photo.rs`).
enum CardReader {
    /// Uma leitura por orientação, porque a cartela pode estar deitada ou de ponta-cabeça.
    /// Cada texto vem com três cantos em pixels: superior esquerdo, superior direito e inferior esquerdo.
    static func read(_ image: CGImage) -> [[[String: Any]]] {
        let turns: [CGImagePropertyOrientation] = [.up, .right, .down, .left]
        var passes = [[[String: Any]]](repeating: [], count: turns.count)
        let lock = NSLock()
        DispatchQueue.concurrentPerform(iterations: turns.count) { i in
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = false
            try? VNImageRequestHandler(cgImage: image, orientation: turns[i]).perform([request])
            let side = i % 2 == 1
            let w = Double(side ? image.height : image.width), h = Double(side ? image.width : image.height)
            let texts = (request.results ?? []).compactMap { box -> [String: Any]? in
                guard let text = box.topCandidates(1).first?.string else { return nil }
                let corners = [box.topLeft, box.topRight, box.bottomLeft].map { [$0.x * w, (1 - $0.y) * h] }
                return ["text": text, "at": corners]
            }
            lock.withLock { passes[i] = texts }
        }
        return passes
    }
}
