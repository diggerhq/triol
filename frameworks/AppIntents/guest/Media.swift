// SPDX-License-Identifier: Apache-2.0
import Foundation

public struct IntentFile {
    public let fileURL: URL?
    public init(fileURL: URL) { self.fileURL = fileURL }
}

extension DisplayRepresentation {
    public struct Image {
        public let data: Data
        public let isTemplate: Bool?
        public init(data: Data, isTemplate: Bool? = nil) {
            self.data = data
            self.isTemplate = isTemplate
        }
    }

    public init(title: LocalizedStringResource, subtitle: LocalizedStringResource?, image: Image?) {
        self.init(title: title, subtitle: subtitle)
        self.image = image
    }
}
