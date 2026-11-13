import CrampetDesignSystem
import SwiftUI

/// Where a step an agent takes stands, as shadcn's Trace has it: the title says it too, in words,
/// since color and motion alone don't reach everyone.
public enum TraceStatus: Sendable, Hashable, CaseIterable {
  case done
  /// In progress: the title is in the present tense and shimmers.
  case running
  case failed
  /// Done, with something to look at.
  case warning
  /// Not started, as a plan's later step.
  case pending
}

/// The lines of an agent's steps, on a hairline that ties them to the message above.
public struct Trace<Content: View>: View {
  private let content: Content

  public init(@ViewBuilder content: () -> Content) {
    self.content = content()
  }

  public var body: some View {
    VStack(alignment: .leading, spacing: Space.xxs) { content }
      .padding(.leading, Space.md)
      .overlay(alignment: .leading) {
        Rectangle().fill(.hairline).frame(width: Stroke.hairline)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
  }
}

/// One step: an icon, a one-line title that truncates and a detail (a target, a count, a
/// duration) that doesn't.
public struct TraceLine: View {
  private let title: Text
  private let systemImage: String
  private let detail: Text?
  private let status: TraceStatus
  private let tint: Color?

  /// `tint` colors the icon when the step's status doesn't: a marked step's check.
  public init(
    _ title: Text, systemImage: String, detail: Text? = nil, status: TraceStatus = .done,
    tint: Color? = nil
  ) {
    self.title = title
    self.systemImage = systemImage
    self.detail = detail
    self.status = status
    self.tint = tint
  }

  public var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
      Image(systemName: systemImage)
        .foregroundStyle(iconColor)
        .frame(width: Space.lg)
      title
        .foregroundStyle(titleColor)
        .lineLimit(1)
        .truncationMode(.tail)
        .shimmering(status == .running)
      if let detail {
        detail
          .font(.caption)
          .foregroundStyle(status == .failed ? Color.fail.opacity(0.8) : .inkSubtle)
          .lineLimit(1)
          .layoutPriority(1)
      }
    }
    .font(.callout)
    .frame(minHeight: 22)
    .accessibilityElement(children: .combine)
  }

  private var iconColor: Color {
    switch status {
    case .done: tint ?? .inkSubtle
    case .running: .running
    case .failed: .fail
    case .warning: .attention
    case .pending: .inkSubtle
    }
  }

  private var titleColor: Color {
    switch status {
    case .done, .warning: .inkMuted
    case .running: .ink
    case .failed: .fail
    case .pending: .inkSubtle
    }
  }
}

/// A line that opens to more: a summary to its steps, a step to its output. Closed by default and
/// open while `isRunning`, until the person opens or closes it.
public struct TraceDisclosure<Label: View, Content: View>: View {
  private let isRunning: Bool
  private let label: Label
  private let content: Content
  @State private var choice: Bool?
  @State private var isHovered = false

  public init(
    isRunning: Bool = false, @ViewBuilder label: () -> Label, @ViewBuilder content: () -> Content
  ) {
    self.isRunning = isRunning
    self.label = label()
    self.content = content()
  }

  private var isExpanded: Bool { choice ?? isRunning }

  public var body: some View {
    VStack(alignment: .leading, spacing: Space.xxs) {
      Button {
        withAnimation(.snappy(duration: 0.2)) { choice = !isExpanded }
      } label: {
        HStack(spacing: Space.sm) {
          label
          Spacer(minLength: 0)
          Image(systemName: "chevron.right")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(.inkSubtle)
            .rotationEffect(.degrees(isExpanded ? 90 : 0))
        }
        .padding(.horizontal, Space.xs)
        .background(
          isHovered ? Color.raised : .clear,
          in: .rect(cornerRadius: Radius.control, style: .continuous)
        )
        .padding(.horizontal, -Space.xs)
        .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .onHover { isHovered = $0 }
      .accessibilityValue(isExpanded ? Text("Expanded") : Text("Collapsed"))
      if isExpanded {
        content
          .padding(.leading, Space.xl)
          .transition(.opacity)
      }
    }
  }
}

/// A step's output under its line: a message, a log, a file.
public struct TraceDetail<Content: View>: View {
  private let content: Content

  public init(@ViewBuilder content: () -> Content) {
    self.content = content()
  }

  public var body: some View {
    content
      .font(.code)
      .foregroundStyle(.inkMuted)
      .textSelection(.enabled)
      .padding(.horizontal, Space.md)
      .padding(.vertical, Space.sm)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(.raised, in: .rect(cornerRadius: Radius.control, style: .continuous))
      .padding(.bottom, Space.xs)
  }
}
