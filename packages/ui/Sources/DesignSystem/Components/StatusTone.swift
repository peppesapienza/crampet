import SwiftUI

/// What a status means at a glance, without the domain's words: Workspace and Features map
/// session, run and step states to a tone (DesignSystem never imports the domain, ADR-0014).
public enum StatusTone: Sendable, Hashable, CaseIterable {
  /// Queued, cancelled, skipped, or a plain tag.
  case neutral
  case running
  case pass
  case fail
  case attention
  /// An agent's work: a proposal, a draft.
  case agent

  public var color: Color {
    switch self {
    case .neutral: .inkSubtle
    case .running: .running
    case .pass: .pass
    case .fail: .fail
    case .attention: .attention
    case .agent: .glacier
    }
  }

  /// Running and needs-input are the states that change on their own, so only they move.
  var pulses: Bool { self == .running || self == .attention }
}
