/// A project's identity: the UUID `crampet init` writes into `crampet.yaml` (`project.id`) and
/// the repo commits, so a project keeps it on every clone, machine and CI runner, and after it
/// moves (D36). Not derived from the project's path.
public struct ProjectID: RawRepresentable, Hashable, Codable, Sendable, ExpressibleByStringLiteral,
  CustomStringConvertible
{
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  public init(stringLiteral value: String) {
    self.init(rawValue: value)
  }

  public var description: String { rawValue }
}
