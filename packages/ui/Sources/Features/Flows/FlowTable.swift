import AppKit
import CrampetDesignSystem
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The flows, one per row: tags, steps, the worst selector grade, the last result and its time.
/// Rows in a panel as tall as they are, not a `Table`, whose stripes, filler rows and bold
/// headers fight the flat content (D56).
struct FlowTable: View {
  @Bindable var model: FlowsModel
  @State private var width: CGFloat = 0

  var body: some View {
    let visible = model.visibleRows
    ScrollView {
      VStack(alignment: .leading, spacing: Space.lg) {
        header
        if model.rows.isEmpty {
          ContentUnavailableView(
            "No Flows Yet", systemImage: "list.bullet.rectangle",
            description: Text(
              "Describe a journey in New Flow, or add a .flow.yaml to .crampet/flows."))
        } else {
          filters(shown: visible.count)
          if visible.isEmpty {
            ContentUnavailableView.search(text: model.searchText)
          } else {
            table(visible, columns: FlowColumns(width: width))
          }
        }
      }
      .padding(Space.xl)
      .onGeometryChange(for: CGFloat.self) {
        $0.size.width
      } action: {
        width = $0
      }
    }
  }

  private var header: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("Flows").font(.title2.weight(.semibold))
        Text(".crampet/flows · read fresh from disk on every visit")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      Button("Reveal in Finder", systemImage: "folder") {
        NSWorkspace.shared.activateFileViewerSelecting([model.folder])
      }
      .buttonStyle(.crampet(.secondary))
    }
  }

  private func filters(shown: Int) -> some View {
    HStack(spacing: Space.sm) {
      TextField("Search flows", text: $model.searchText)
        .textFieldStyle(.crampet)
        .frame(maxWidth: 240)
      ForEach(model.tags, id: \.self) { tag in
        Button {
          model.selectedTag = model.selectedTag == tag ? nil : tag
        } label: {
          TagChip(tag, isSelected: model.selectedTag == tag)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(model.selectedTag == tag ? .isSelected : [])
      }
      Spacer(minLength: Space.sm)
      Text("\(shown) of \(model.rows.count)")
        .font(.caption)
        .foregroundStyle(.inkSubtle)
        .monospacedDigit()
    }
  }

  private func table(_ rows: [FlowRow], columns: FlowColumns) -> some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return VStack(spacing: 0) {
      FlowHeaderRow(columns: columns)
      ForEach(rows) { row in
        Rectangle().fill(.hairline).frame(height: Stroke.hairline)
        Button {
          model.openedFlow = row.id
        } label: {
          FlowRowView(row: row, columns: columns)
        }
        .buttonStyle(FlowRowButtonStyle())
        .accessibilityHint("Opens the flow")
      }
    }
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    .clipShape(shape)
  }
}

/// Which columns fit: Duration goes first in a narrow window, then Steps, then Tags; the flow,
/// its grade and its last result always show.
struct FlowColumns {
  static let tags: CGFloat = 150
  static let steps: CGFloat = 44
  static let selectors: CGFloat = 64
  static let lastRun: CGFloat = 168
  static let duration: CGFloat = 64

  let showsTags: Bool
  let showsSteps: Bool
  let showsDuration: Bool

  init(width: CGFloat) {
    showsDuration = width >= 820 || width == 0
    showsSteps = width >= 700 || width == 0
    showsTags = width >= 600 || width == 0
  }
}

private struct FlowHeaderRow: View {
  let columns: FlowColumns

  var body: some View {
    HStack(spacing: Space.md) {
      Text("Flow").frame(maxWidth: .infinity, alignment: .leading)
      if columns.showsTags {
        Text("Tags").frame(width: FlowColumns.tags, alignment: .leading)
      }
      if columns.showsSteps {
        Text("Steps").frame(width: FlowColumns.steps, alignment: .trailing)
      }
      Text("Selectors").frame(width: FlowColumns.selectors, alignment: .leading)
      Text("Last Run").frame(width: FlowColumns.lastRun, alignment: .leading)
      if columns.showsDuration {
        Text("Duration").frame(width: FlowColumns.duration, alignment: .trailing)
      }
    }
    .font(.caption.weight(.medium))
    .foregroundStyle(.inkSubtle)
    .lineLimit(1)
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.sm)
  }
}

private struct FlowRowView: View {
  let row: FlowRow
  let columns: FlowColumns

  var body: some View {
    HStack(spacing: Space.md) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text(row.flow.name).fontWeight(.medium).foregroundStyle(.ink)
        Text(row.id.rawValue).font(.code).foregroundStyle(.inkSubtle)
      }
      .lineLimit(1)
      .frame(maxWidth: .infinity, alignment: .leading)
      if columns.showsTags {
        HStack(spacing: Space.xs) {
          ForEach(row.flow.tags, id: \.self) { TagChip($0) }
        }
        .frame(width: FlowColumns.tags, alignment: .leading)
      }
      if columns.showsSteps {
        Text("\(row.stepCount)")
          .monospacedDigit()
          .frame(width: FlowColumns.steps, alignment: .trailing)
      }
      Group {
        if let grade = row.worstGrade {
          SelectorGradeBadge(grade.badge).help("The weakest selector in this flow")
        } else {
          Text("–").foregroundStyle(.inkSubtle)
        }
      }
      .frame(width: FlowColumns.selectors, alignment: .leading)
      LastResultCell(result: row.lastResult)
        .frame(width: FlowColumns.lastRun, alignment: .leading)
      if columns.showsDuration {
        Text(row.lastResult?.duration.brief ?? "")
          .font(.code)
          .foregroundStyle(.inkSubtle)
          .frame(width: FlowColumns.duration, alignment: .trailing)
      }
    }
    .foregroundStyle(.ink)
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.sm)
    .contentShape(.rect)
  }
}

/// A row that raises on hover and press, as the prototype's table rows do.
private struct FlowRowButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    Row(configuration: configuration)
  }

  private struct Row: View {
    let configuration: Configuration
    @State private var isHovered = false

    var body: some View {
      configuration.label
        .background(configuration.isPressed || isHovered ? Color.raised : .clear)
        .onHover { isHovered = $0 }
    }
  }
}

/// When a flow last ran and how it ended; "Never run" before that.
struct LastResultCell: View {
  let result: RecordedResult?

  var body: some View {
    if let result {
      HStack(spacing: Space.sm) {
        StatusBadge(result.status.title, tone: result.status.tone)
        Text(result.finishedAt, format: .relative(presentation: .named, unitsStyle: .abbreviated))
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
      }
    } else {
      Text("Never run").font(.callout).foregroundStyle(.inkSubtle)
    }
  }
}

/// The inspector's selector debt: how many flows have each grade as their weakest.
struct FlowGradesSection: View {
  let model: FlowsModel

  var body: some View {
    Section("Weakest Selector") {
      ForEach(ElementSelector.Grade.allCases, id: \.self) { grade in
        LabeledContent {
          Text("\(model.flowCount(weakestGrade: grade))").monospacedDigit()
        } label: {
          HStack(spacing: Space.sm) {
            SelectorGradeBadge(grade.badge)
            Text(grade.basis)
          }
        }
      }
    }
  }
}

/// The inspector beside a flow: how it last ran and what it needs to run.
struct FlowInspectorSections: View {
  let row: FlowRow

  var body: some View {
    Section("Last Run") {
      if let result = row.lastResult {
        LabeledContent("Result") {
          StatusBadge(result.status.title, tone: result.status.tone)
        }
        LabeledContent("Finished") {
          Text(result.finishedAt, format: .relative(presentation: .named, unitsStyle: .abbreviated))
        }
        LabeledContent("Duration") { Text(result.duration.brief).monospacedDigit() }
        if let stoppedAt = result.stoppedAt {
          LabeledContent("Stopped At") { Text(stoppedAt.description).font(.code) }
        }
      } else {
        Text("Never run").foregroundStyle(.inkSubtle)
      }
    }
    Section("Needs") {
      LabeledContent("Variables") { names(row.flow.valueNames) }
      LabeledContent("Secrets") { names(row.flow.secretNames) }
      LabeledContent("Environments") {
        Text(row.flow.environments.isEmpty ? "any" : row.flow.environments.formatted())
      }
    }
  }

  private func names(_ names: [String]) -> some View {
    Text(names.isEmpty ? "none" : names.joined(separator: "\n"))
      .font(names.isEmpty ? .body : .code)
      .multilineTextAlignment(.trailing)
      .textSelection(.enabled)
  }
}
