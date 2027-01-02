// SPDX-License-Identifier: Apache-2.0
@preconcurrency public protocol Transferable: Sendable {
    associatedtype Representation: TransferRepresentation
    @TransferRepresentationBuilder<Self>
    static var transferRepresentation: Representation { get }
}

public protocol TransferRepresentation<Item>: Sendable {
    associatedtype Item: Transferable
    associatedtype Body: TransferRepresentation
    @TransferRepresentationBuilder<Item>
    var body: Body { get }
}

// A single representation, with no tuple or conditional composition yet.
@resultBuilder public struct TransferRepresentationBuilder<Item: Transferable> {
    public static func buildBlock<R: TransferRepresentation<Item>>(_ value: R) -> R {
        value
    }
}
