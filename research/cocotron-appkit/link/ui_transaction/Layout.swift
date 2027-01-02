// SPDX-License-Identifier: Apache-2.0
import SwiftUI
public func transactionSize()->Int {MemoryLayout<Transaction>.size}
public func stateSize()->Int {MemoryLayout<State<Bool>>.size}
public func boolSize()->Int {MemoryLayout<Binding<Bool>>.size}
public func boolStride()->Int {MemoryLayout<Binding<Bool>>.stride}
public func doubleSize()->Int {MemoryLayout<Binding<Double>>.size}
public func stringSize()->Int {MemoryLayout<Binding<String>>.size}
public func project(_ state: State<Bool>)->Binding<Bool> { state.projectedValue }
public func make(_ get: @escaping () -> Double,_ set:@escaping(Double)->Void)->Binding<Double> {Binding(get:get,set:set)}
public func constant(_ value:String)->Binding<String>{Binding.constant(value)}
public func transact(_ t: Transaction, _ body: ()->Int)->Int {withTransaction(t,body)}
