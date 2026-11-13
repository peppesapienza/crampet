import CrampetDesignSystem
import SwiftUI

/// Who speaks in a feed: a name, the letter its badge shows and the tint that tells it from the
/// other agents.
public struct AgentIdentity: Hashable, Sendable {
  public let name: String
  public let initial: String
  public let tint: Color

  public init(_ name: String, initial: String? = nil, tint: Color) {
    self.name = name
    self.initial = initial ?? String(name.prefix(1)).uppercased()
    self.tint = tint
  }
}

/// An agent's square badge, its initial on its tint.
public struct AgentBadge: View {
  private let identity: AgentIdentity

  private static let size: CGFloat = 24

  public init(_ identity: AgentIdentity) {
    self.identity = identity
  }

  public var body: some View {
    RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      .fill(identity.tint)
      .frame(width: Self.size, height: Self.size)
      .overlay {
        Text(identity.initial).font(.subheadline.weight(.bold)).foregroundStyle(.canvas)
      }
      .accessibilityHidden(true)
  }
}

/// One agent turn: its badge and name, a detail such as the model, then what it said and did.
public struct AgentMessage<Content: View>: View {
  private let identity: AgentIdentity
  private let detail: Text?
  private let content: Content

  public init(_ identity: AgentIdentity, detail: Text? = nil, @ViewBuilder content: () -> Content) {
    self.identity = identity
    self.detail = detail
    self.content = content()
  }

  public var body: some View {
    HStack(alignment: .top, spacing: Space.sm) {
      AgentBadge(identity)
      VStack(alignment: .leading, spacing: Space.sm) {
        HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
          Text(identity.name).font(.callout.weight(.semibold)).foregroundStyle(.ink)
          if let detail {
            detail.font(.subheadline.monospaced()).foregroundStyle(.inkSubtle).lineLimit(1)
          }
        }
        // The badge is 24 pt; the name's line sits on its middle.
        .frame(minHeight: 24)
        content
          .font(.body)
          .foregroundStyle(.ink)
          .textSelection(.enabled)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .accessibilityElement(children: .contain)
    .accessibilityLabel(identity.name)
  }
}
