// SPDX-License-Identifier: Apache-2.0
import SwiftUI

// Compile as a separate ARM64 client. No probe symbols enter SwiftUI.
public func emptySize() -> Int { MemoryLayout<EmptyView>.size }
public func erasedSize() -> Int { MemoryLayout<AnyView>.size }
public func groupSize() -> Int { MemoryLayout<Group<Text>>.size }
public func tupleSize() -> Int { MemoryLayout<TupleView<(Text, Color)>>.size }
public func choiceSize() -> Int { MemoryLayout<_ConditionalContent<Text, Color>>.size }
public func choiceStride() -> Int { MemoryLayout<_ConditionalContent<Text, Color>>.stride }
public func emptyChoiceSize() -> Int { MemoryLayout<_ConditionalContent<EmptyView, EmptyView>>.size }
public func erase<V: View>(_ value: V) -> AnyView { AnyView(value) }
public func tuple<T>(_ value: T) -> TupleView<T> { TupleView(value) }
