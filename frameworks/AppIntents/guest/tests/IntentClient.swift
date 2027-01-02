import Foundation
import AppIntents

struct Read: AppIntent {
    static var title: LocalizedStringResource { "Read" }
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: "read back")
    }
}

enum Failure: Error { case expected }

struct Write: AppIntent {
    static let persistentIdentifier = "client.write"
    static var title: LocalizedStringResource { "Write" }
    static var description: IntentDescription? { .init("Save") }
    static var authenticationPolicy: IntentAuthenticationPolicy { .requiresAuthentication }
    static var openAppWhenRun: Bool { true }
    var fail = false

    func perform() async throws -> some IntentResult {
        if fail { throw Failure.expected }
        return .result()
    }
}

func run<I: AppIntent>(_ intent: I) async throws -> I.PerformResult {
    _ = I.parameterSummary
    return try await intent.perform()
}

@main struct Client {
    static func main() async throws { try await check() }

    nonisolated static func check() async throws {
        precondition(Read.persistentIdentifier == "IntentClient.Read")
        precondition(Read.description == nil && !Read.openAppWhenRun)
        precondition(Read.authenticationPolicy == .alwaysAllowed)
        precondition(Write.persistentIdentifier == "client.write")
        precondition(Write.description?.text.key == "Save" && Write.openAppWhenRun)
        precondition(Write.authenticationPolicy == .requiresAuthentication)
        let result = try await run(Read())
        precondition(result.value == "read back")
        _ = try await run(Write())
        let optional: IntentResultContainer<String?, Never, Never, Never> = .result(value: nil)
        guard case .some(.none) = optional.value else { fatalError("lost explicit nil") }
        var write = Write()
        write.fail = true
        do {
            _ = try await run(write)
            fatalError("missing perform error")
        } catch Failure.expected {}
        print("AppIntent dispatch and results passed")
    }
}
