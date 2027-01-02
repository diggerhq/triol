import AppIntents
import Foundation

@main struct Client {
    static func main() {
        let file = IntentFile(fileURL: URL(fileURLWithPath: "/tmp/image"))
        precondition(file.fileURL?.path == "/tmp/image")
        let original = DisplayRepresentation(title: "Image", subtitle: nil,
            image: .init(data: Data([0, 255, 1]), isTemplate: false))
        var copy = original
        copy.image = nil
        precondition(copy.image == nil && original.image?.data.bytes == [0, 255, 1])
        precondition(original.image?.isTemplate == false)
        copy.image = .init(data: Data([]))
        precondition(copy.image?.isTemplate == nil && copy.image?.data.bytes == [])
        print("File URL and display image value semantics passed")
    }
}
