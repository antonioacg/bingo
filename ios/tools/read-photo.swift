// Mostra em JSON o que o app leria de uma foto. Uso: ios/tools/read-photo.sh foto.jpg
import Foundation
import ImageIO

@main enum Tool {
    static func main() throws {
        let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: CommandLine.arguments[1]) as CFURL, nil)!
        let passes = CardReader.read(CGImageSourceCreateImageAtIndex(src, 0, nil)!)
        print(String(data: try JSONSerialization.data(withJSONObject: passes, options: [.sortedKeys]), encoding: .utf8)!)
    }
}
