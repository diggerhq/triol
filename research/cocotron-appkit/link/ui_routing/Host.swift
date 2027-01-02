// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Foundation

final class Receiver: DropDelegate {
    var events: [String] = []
    var accepts = true, result = true
    var proposal: DropOperation?
    var onPerform: (() -> Void)?
    var received: [Data] = []
    func validateDrop(info: DropInfo) -> Bool {
        events.append("validate")
        return accepts
    }
    func dropEntered(info: DropInfo) { events.append("enter") }
    func dropUpdated(info: DropInfo) -> DropProposal? {
        events.append("update")
        return proposal.map { DropProposal(operation: $0) }
    }
    func dropExited(info: DropInfo) { events.append("exit") }
    func performDrop(info: DropInfo) -> Bool {
        events.append("perform")
        onPerform?()
        received = info.itemProviders(for: ["text"]).compactMap { $0["text"] }
        return result
    }
}

@main struct Test {
    static func main() {
        let url = URL(string: "https://example.invalid/path?a=1")!
        var env = EnvironmentValues()
        var answers: [Bool] = [], actions: [URL] = []
        env.openURL(url) { answers.append($0) }
        let copy = env
        env[keyPath: \.openURL] = OpenURLAction { actions.append($0); return .handled }
        env.openURL(url)
        env.openURL(url) { answers.append($0) }
        copy.openURL(url) { answers.append($0) }
        env.openURL = OpenURLAction(handler: { _ in .discarded }, system: { _ in fatalError() })
        env.openURL(url) { answers.append($0) }
        for accepted in [true, false] {
            env.openURL = OpenURLAction(handler: { _ in .systemAction }, system: {
                actions.append($0)
                return accepted
            })
            env.openURL(url) { answers.append($0) }
        }
        precondition(answers == [false,true,false,false,true,false] && actions == Array(repeating: url, count: 4))

        let point = CGPoint(x: 3, y: 4)
        let a = Data([1]), b = Data([2])
        let info = DropInfo(location: point, items: [["text": a,"image": b],["image": a],["text": b]])
        let bad = DropInfo(location: .zero, items: [["image": b]])
        precondition(info.location == point && info.itemProviders(for: ["text","image"]).count == 3)
        precondition(!info.hasItemsConforming(to: []))
        let delegate = Receiver(), outer = Receiver()
        let session = DropSession()
        let leaf = Text(String("Drop")).onDrop(of: ["text"], delegate: delegate)
        _ = session.mount(leaf.onDrop(of: ["text"], delegate: outer))
        precondition(!session.enter(bad) && delegate.events.isEmpty)
        precondition(session.enter(info) && session.update(info) == .copy)
        delegate.proposal = .move
        precondition(session.update(info) == .move)
        delegate.proposal = nil
        precondition(session.update(info) == .move && session.perform() && !session.perform())
        precondition(delegate.received == [a,b] && outer.events.isEmpty)
        precondition(delegate.events == ["validate","enter","update","update","update","perform"])
        _ = session.mount(leaf)
        delegate.accepts = false
        precondition(!session.enter(info) && !session.perform())
        delegate.accepts = true
        for op in [DropOperation.forbidden, .cancel] {
            delegate.proposal = op
            precondition(session.enter(info) && session.update(info) == op && !session.perform())
            precondition(delegate.events.last == "exit")
        }
        precondition(session.enter(info) && session.update(bad) == nil && !session.perform())
        precondition(session.enter(info))
        session.cancel()
        session.cancel()
        precondition(!session.perform() && delegate.events.suffix(2) == ["enter","exit"])
        delegate.result = false
        delegate.onPerform = { [weak session] in precondition(session?.perform() == false) }
        precondition(session.enter(info) && !session.perform() && delegate.events.last == "perform")
        print("PASS URL routing, ordered providers, validation, cancellation, rejection and single delivery")
    }
}
