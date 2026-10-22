import CrampetDesignSystem
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The flows, one per row: tags, steps, the worst selector grade, the last result and its time.
struct FlowTable: View {
  @Bindable var model: FlowsModel
  @State private var selection: FlowID?

  var body: some View {
    let visible = model.visibleRows
    VStack(alignment: .leading, spacing: Space.md) {
      filters(shown: visible.count)
      if model.rows.isEmpty {
        ContentUnavailableView(
          "No Flows Yet", systemImage: "list.bullet.rectangle",
          description: Text(
            "Describe a journey in New Flow, or add a .flow.yaml to .crampet/flows."))
      } else if visible.isEmpty {
        ContentUnavailableView.search(text: model.searchText)
      } else {
        table(visible)
      }
    }
    .padding(Space.lg)
  }

  private func filters(shown: Int) -> some View {
    HStack(spacing: Space.sm) {
      TextField("Search flows", text: $model.searchText)
        .textFieldStyle(.crampet)
        .frame(maxWidth: 260)
      ForEach(model.tags, id: \.self) { tag in
        Button {
          model.selectedTag = model.selectedTag == tag ? nil : tag
        } label: {
          TagChip(tag, isSelected: model.selectedTag == tag)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(model.selectedTag == tag ? .isSelected : [])
      }
      Spacer()
      Text("\(shown) of \(model.rows.count)")
        .font(.caption)
        .foregroundStyle(.inkSubtle)
    }
  }

  private func table(_ rows: [FlowRow]) -> some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return Table(rows, selection: $selection) {
      TableColumn("Flow") { row in
        VStack(alignment: .leading, spacing: Space.xxs) {
          Text(row.flow.name)
            .foregroundStyle(.ink)
          Text(row.id.rawValue)
            .font(.code)
            .foregroundStyle(.inkSubtle)
        }
      }
      .width(min: 200, ideal: 280)
      TableColumn("Tags") { row in
        HStack(spacing: Space.xs) {
          ForEach(row.flow.tags, id: \.self) { TagChip($0) }
        }
      }
      .width(min: 100, ideal: 160)
      TableColumn("Steps") { row in
        Text("\(row.stepCount)").monospacedDigit()
      }
      .width(48)
      TableColumn("Selectors") { row in
        if let grade = row.worstGrade {
          SelectorGradeBadge(grade.badge)
            .help("The weakest selector in this flow")
        } else {
          Text("–").foregroundStyle(.inkSubtle)
        }
      }
      .width(68)
      TableColumn("Last Result") { row in
        LastResultCell(result: row.lastResult)
      }
      .width(min: 130, ideal: 170)
      TableColumn("Duration") { row in
        if let result = row.lastResult {
          Text(result.duration.brief).monospacedDigit()
        }
      }
      .width(72)
    }
    .contextMenu(forSelectionType: FlowID.self) { _ in
    } primaryAction: { ids in
      if let id = ids.first { model.openedFlow = id }
    }
    .scrollContentBackground(.hidden)
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    .clipShape(shape)
  }
}

/// When a flow last ran and how it ended; "Never run" before that.
struct LastResultCell: View {
  let result: RecordedResult?

  var body: some View {
    if let result {
      HStack(spacing: Space.sm) {
        StatusBadge(result.status.title, tone: result.status.tone)
        Text(result.finishedAt, style: .relative)
          .font(.caption)
          .foregroundStyle(.inkSubtle)
      }
    } else {
      Text("Never run").foregroundStyle(.inkSubtle)
    }
  }
}
