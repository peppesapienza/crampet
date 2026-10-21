/// A version of a flow: one distinct canonical text, which the run index stores once (D23).
/// Run results point to the snapshots of every flow that ran. Local to one index: compare
/// canonical texts, not snapshot ids, across machines.
public struct FlowSnapshotID: RawRepresentable, Hashable, Codable, Sendable,
  CustomStringConvertible
{
  public let rawValue: Int64

  public init(rawValue: Int64) {
    self.rawValue = rawValue
  }

  public var description: String { String(rawValue) }
}
