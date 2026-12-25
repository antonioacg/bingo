import Foundation

/// WebSocket para quando há um passe com prazo, que vai num cabeçalho que a página não pode mandar.
@MainActor
final class Sockets {
    private var tasks: [Int: URLSessionWebSocketTask] = [:]
    /// Texto recebido, ou `nil` quando a conexão acaba.
    private let heard: (Int, String?) -> Void

    init(heard: @escaping (Int, String?) -> Void) { self.heard = heard }

    func open(_ id: Int, _ address: String, token: String) {
        guard let url = URL(string: address) else { return heard(id, nil) }
        var request = URLRequest(url: url, timeoutInterval: 15)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let task = URLSession.shared.webSocketTask(with: request)
        tasks[id] = task
        task.resume()
        Task {
            while let message = try? await task.receive() {
                if case .string(let text) = message { heard(id, text) }
            }
            close(id)
            heard(id, nil)
        }
    }

    func send(_ id: Int, _ text: String) { tasks[id]?.send(.string(text)) { _ in } }
    func close(_ id: Int) { tasks.removeValue(forKey: id)?.cancel(with: .goingAway, reason: nil) }
}
