import Swift
public protocol PersistentlyIdentifiable {
    static var persistentIdentifier: String { get }
}
