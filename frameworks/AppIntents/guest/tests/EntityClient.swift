import Foundation
import AppIntents

struct Key: Hashable, EntityIdentifierConvertible {
    let entityIdentifierString: String
    static func entityIdentifier(for string: String) -> Key? {
        string.isEmpty ? nil : Key(entityIdentifierString: string)
    }
}

struct Record: AppEntity {
    static let persistentIdentifier = "test.record"
    static var defaultQuery: Lookup { Lookup() }
    static var typeDisplayRepresentation: TypeDisplayRepresentation {
        .init(name: .init("Record"))
    }
    let id: Key
    var displayRepresentation: DisplayRepresentation {
        .init(title: .init("Record " + id.entityIdentifierString))
    }
}

enum Failure: Error { case invalid }
struct Lookup: EntityStringQuery {
    typealias Result = [Record]
    typealias Entity = Record
    typealias DefaultValue = Record
    static let persistentIdentifier = "test.lookup"
    func entities(for identifiers: [Key]) async throws -> [Record] {
        if identifiers.contains(where: { $0.entityIdentifierString == "bad" }) {
            throw Failure.invalid
        }
        return identifiers.filter { $0.entityIdentifierString != "missing" }.map(Record.init)
    }
    func suggestedEntities() async throws -> [Record] { try await entities(matching: "first") }
    func entities(matching string: String) async throws -> [Record] {
        try await entities(for: [Key.entityIdentifier(for: string)].compactMap { $0 })
    }
}

@inline(never)
func check<E: AppEntity>(_ type: E.Type) async throws where E.DefaultQuery.Result == [E] {
    let query = E.defaultQuery
    let records = try await query.results()
    precondition(records.count == 1 && records[0].localizedStringResource.text == "Record first")
    let key = E.ID.entityIdentifier(for: "second")!
    let missing = E.ID.entityIdentifier(for: "missing")!
    let titles = try await query.displayRepresentations(for: [missing, key, key])
    precondition(titles.count == 1 && titles[key]?.title.text == "Record second")
    let value = await query.defaultResult()
    precondition(value == nil)
    do {
        _ = try await query.displayRepresentations(for: [E.ID.entityIdentifier(for: "bad")!])
        fatalError("lost query error")
    } catch Failure.invalid {}
}

@main struct Client {
    static func main() async throws {
        try await check(Record.self)
        let _: EmptyResolverSpecification<Record> = Record.defaultResolverSpecification
        let _: Optional<Record>.ValueType = Record(id: .init(entityIdentifierString: "test"))
        precondition(Key.entityIdentifier(for: "") == nil)
        print("PASS entity witnesses, resource lifetime, query results and errors")
    }
}
