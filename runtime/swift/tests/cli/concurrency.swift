import _Concurrency
public func relay<T: AsyncSequence>(_ source: T) async throws -> T.Element? {
    var iterator = source.makeAsyncIterator()
    return try await iterator.next()
}
