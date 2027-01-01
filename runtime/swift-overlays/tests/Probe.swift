// SPDX-License-Identifier: Apache-2.0
#if L16_HOST
@_silgen_name("checkGlobalRoute") private func checkGlobalRoute()
#endif

actor Total {
    private var sum = 0
    func add(_ value: Int) { sum += value }
    func read() -> Int { sum }
}

@main struct Probe {
    static func main() async {
        if CommandLine.arguments.contains("--double") {
            await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
                c.resume()
                c.resume()
            }
            return
        }
        let total = Total()
        let values = AsyncStream<Int> { stream in
            for n in 1...8 { stream.yield(n) }
            stream.finish()
        }
        await withTaskGroup(of: Void.self) { group in
            for await n in values {
                group.addTask {
                    let square = await withCheckedContinuation { c in
                        c.resume(returning: n * n)
                    }
                    await total.add(square)
                }
            }
        }
        let result = await total.read()
        await Task { @MainActor in MainActor.preconditionIsolated() }.value
        #if L16_HOST
        checkGlobalRoute()
        #endif
        print("sum=\(result)")
    }
}
