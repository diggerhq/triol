@main
struct AsyncProbe {
    static func main() async throws {
        print("start")
        #if NEVER
        let task = Task.detached {
            await withUnsafeContinuation { (_: UnsafeContinuation<Void, Never>) in
                print("waiting")
            }
        }
        await task.value
        #else
        async let value = child()
        print(await value)
        try await Task.sleep(nanoseconds: 1_000_000)
        #endif
        print("done")
    }

    static func child() async -> String { "child" }
}
