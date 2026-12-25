import PhotosUI
import UIKit

/// Tira a foto da cartela, ou escolhe uma pronta quando não há câmera.
@MainActor
final class CardCamera: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate, PHPickerViewControllerDelegate {
    private weak var screen: UIViewController?
    private var done: CheckedContinuation<UIImage?, Never>?

    init(from screen: UIViewController) { self.screen = screen }

    func take() async -> CGImage? {
        finish(nil)
        let image: UIImage? = await withCheckedContinuation { done in
            self.done = done
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                let picker = UIImagePickerController()
                picker.sourceType = .camera
                picker.delegate = self
                screen?.present(picker, animated: true)
            } else {
                var config = PHPickerConfiguration()
                config.filter = .images
                let picker = PHPickerViewController(configuration: config)
                picker.delegate = self
                screen?.present(picker, animated: true)
            }
        }
        // As quatro orientações são lidas depois; aqui basta a imagem crua do sensor.
        return image?.cgImage
    }

    private func finish(_ image: UIImage?) {
        done?.resume(returning: image)
        done = nil
    }

    func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
        picker.dismiss(animated: true)
        finish(info[.originalImage] as? UIImage)
    }

    func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
        picker.dismiss(animated: true)
        finish(nil)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let item = results.first?.itemProvider, item.canLoadObject(ofClass: UIImage.self) else { return finish(nil) }
        item.loadObject(ofClass: UIImage.self) { image, _ in
            Task { @MainActor in self.finish(image as? UIImage) }
        }
    }
}
