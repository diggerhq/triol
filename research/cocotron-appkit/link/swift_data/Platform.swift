#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif
enum Platform {
    static let pageSize = Int(getpagesize())
    static func roundDownToMultipleOfPageSize(_ n: Int) -> Int { n - n % pageSize }
    static func roundUpToMultipleOfPageSize(_ n: Int) -> Int {
        roundDownToMultipleOfPageSize(n + pageSize - 1)
    }
    static func copyMemoryPages(_ src: UnsafeRawPointer, _ dst: UnsafeMutableRawPointer, _ n: Int) {
        memmove(dst, src, n)
    }
}
