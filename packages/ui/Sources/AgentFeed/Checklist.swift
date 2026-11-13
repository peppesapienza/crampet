import CrampetDesignSystem
import SwiftUI

/// A step of the work an agent session follows, as its checklist shows it.
public struct ChecklistItem: Hashable, Sendable {
  public enum State: Sendable, Hashable, CaseIterable {
    case done, current, pending
  }

  public let title: String
  public let state: State

  public init(_ title: String, state: State) {
    self.title = title
    self.state = state
  }
}

/// The session's plan as a strip pinned above its feed (shadcn's Plan and Queue): how far it got,
/// and each step ticked off. Sections, such as the plan's steps and the stages after them, are
/// split by a hairline.
public struct Checklist: View {
  private let title: Text
  private let sections: [[ChecklistItem]]

  public init(_ title: Text, sections: [[ChecklistItem]]) {
    self.title = title
    self.sections = sections
  }

  public var body: some View {
    let items = sections.flatMap(\.self)
    let done = items.count { $0.state == .done }
    HStack(spacing: Space.md) {
      title.font(.callout.weight(.semibold)).foregroundStyle(.ink)
      ProgressView(value: Double(done), total: Double(max(items.count, 1)))
        .progressViewStyle(.linear)
        .tint(.pass)
        .frame(width: 64)
        .accessibilityLabel(Text("\(done) of \(items.count) done"))
      ScrollView(.horizontal) {
        HStack(spacing: Space.md) {
          ForEach(Array(sections.enumerated()), id: \.offset) { index, section in
            if index > 0 {
              Rectangle().fill(.hairlineStrong).frame(width: Stroke.hairline, height: Space.md)
            }
            ForEach(Array(section.enumerated()), id: \.offset) { _, item in
              ItemView(item: item)
            }
          }
        }
      }
      .scrollIndicators(.never)
    }
    .padding(.horizontal, Space.xl)
    .padding(.vertical, Space.sm)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(.surface)
  }

  private struct ItemView: View {
    let item: ChecklistItem

    var body: some View {
      Label {
        Text(item.title)
          .foregroundStyle(item.state == .current ? Color.ink : .inkMuted)
          .fontWeight(item.state == .current ? .medium : .regular)
          .lineLimit(1)
      } icon: {
        switch item.state {
        case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.pass)
        case .current: Image(systemName: "circle.inset.filled").foregroundStyle(.running)
        case .pending: Image(systemName: "circle").foregroundStyle(.inkSubtle)
        }
      }
      .font(.callout)
      .accessibilityValue(stateWords)
    }

    private var stateWords: Text {
      switch item.state {
      case .done: Text("Done")
      case .current: Text("In progress")
      case .pending: Text("Not started")
      }
    }
  }
}
