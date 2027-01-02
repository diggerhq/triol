// SPDX-License-Identifier: Apache-2.0
import CoreTransferable

struct Message: Transferable {
    let text: String
    static var transferRepresentation: Envelope { Envelope() }
}

struct Envelope: TransferRepresentation {
    typealias Item = Message
    var body: TextBytes { TextBytes() }
}

// An idempotent representation for exercising the generic witness calls.
struct TextBytes: TransferRepresentation {
    typealias Item = Message
    var body: Self { self }
    func encode(_ value: Message) -> [UInt8] { Array(value.text.utf8) }
}

func body<T: Transferable>(of _: T.Type) -> T.Representation.Body {
    T.transferRepresentation.body
}

#if WRONG_ITEM
struct Unrelated: Transferable {
    static var transferRepresentation: Envelope { Envelope() }
}
#endif

let bytes = body(of: Message.self)
precondition(bytes.encode(Message(text: "Aé")) == [65, 195, 169])
precondition(bytes.encode(Message(text: "")) == [])
