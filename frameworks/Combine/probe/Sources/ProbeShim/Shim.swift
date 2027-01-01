// One import for both worlds: Apple's Combine on a Mac, OpenCombine elsewhere.
import Foundation
import Dispatch
#if canImport(Combine)
@_exported import Combine
public typealias ProbeQueueScheduler = DispatchQueue
public func probeScheduler(_ q: DispatchQueue) -> DispatchQueue { q }
public let probeCombineImpl = "apple-combine"
#else
@_exported import OpenCombine
@_exported import OpenCombineDispatch
public typealias ProbeQueueScheduler = DispatchQueue.OCombine
public func probeScheduler(_ q: DispatchQueue) -> DispatchQueue.OCombine { q.ocombine }
public let probeCombineImpl = "opencombine"
#endif
