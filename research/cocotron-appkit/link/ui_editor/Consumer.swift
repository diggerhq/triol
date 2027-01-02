// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct Document {
    public let editor: TextEditor
    public init(_ text: Binding<String>) { editor = TextEditor(text: text) }
    public var content: any View { editor }
}
