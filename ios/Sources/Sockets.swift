import Foundation

/// WebSocket para quando há um passe com prazo, que vai num cabeçalho que a página não pode mandar.
@MainActor
final class Sockets {
    private var tasks: [Int: URLSessionWebSocketTask] = [:]
    /// Cada página conta os números do começo: o que era de uma não pode chegar à seguinte.
    private var page = 0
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
        let page = page
        Task {
            while let message = try? await task.receive(), page == self.page {
                if case .string(let text) = message { heard(id, text) }
            }
            guard page == self.page else { return }
            close(id)
            heard(id, nil)
        }
    }

    func send(_ id: Int, _ text: String) { tasks[id]?.send(.string(text)) { _ in } }
    func close(_ id: Int) { tasks.removeValue(forKey: id)?.cancel(with: .goingAway, reason: nil) }
    /// A página que abriu as conexões não existe mais.
    func reset() {
        page += 1
        for id in tasks.keys { close(id) }
    }
}
