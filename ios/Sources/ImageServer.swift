import Foundation
import Network

/// Entrega ao Chromecast a última imagem do painel, pela rede da casa.
@MainActor
final class ImageServer {
    var image: Data? { didSet { if image != nil { version += 1 } } }
    private var version = 0
    private var listener: NWListener?
    /// Só quem recebeu o endereço (a TV) consegue pedir a imagem.
    private let secret = UUID().uuidString

    /// Endereço da imagem atual, ou `nil` sem Wi-Fi. Muda a cada imagem para a TV não usar a antiga.
    func url() async -> URL? {
        for _ in 0..<40 {
            if case .ready = listener?.state { break }
            switch listener?.state {
            case nil, .failed, .cancelled: start()
            default: break
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
        guard case .ready = listener?.state, let port = listener?.port, let ip = Self.localAddress() else { return nil }
        return URL(string: "http://\(ip):\(port.rawValue)/\(secret)/\(version).jpg")
    }

    private func start() {
        listener = try? NWListener(using: .tcp)
        listener?.newConnectionHandler = { [weak self] c in
            c.start(queue: .main)
            Task { @MainActor in self?.answer(c, Data()) }
        }
        listener?.start(queue: .main)
    }

    private func answer(_ c: NWConnection, _ got: Data) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 8192) { [weak self] data, _, end, error in
            Task { @MainActor in
                guard let self, let data, error == nil, got.count < 16_384 else { return c.cancel() }
                let request = got + data
                guard request.range(of: Data("\r\n\r\n".utf8)) != nil else { return end ? c.cancel() : self.answer(c, request) }
                let ok = String(decoding: request, as: UTF8.self).split(separator: " ").dropFirst().first?.hasPrefix("/\(self.secret)/") == true
                let body = ok ? self.image ?? Data() : Data()
                let head = "HTTP/1.1 \(ok ? "200 OK" : "404 Not Found")\r\nContent-Type: image/jpeg\r\nContent-Length: \(body.count)\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
                c.send(content: Data(head.utf8) + body, isComplete: true, completion: .contentProcessed { _ in c.cancel() })
            }
        }
    }

    /// O Wi-Fi (en0) de preferência; senão, outra rede local.
    private static func localAddress() -> String? {
        var list: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&list) == 0 else { return nil }
        defer { freeifaddrs(list) }
        var other: String?
        for i in sequence(first: list, next: { $0?.pointee.ifa_next }) {
            guard let a = i?.pointee, a.ifa_addr?.pointee.sa_family == UInt8(AF_INET) else { continue }
            let name = String(cString: a.ifa_name)
            guard name.hasPrefix("en") else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            getnameinfo(a.ifa_addr, socklen_t(a.ifa_addr.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
            if name == "en0" { return String(cString: host) }
            other = other ?? String(cString: host)
        }
        return other
    }
}
