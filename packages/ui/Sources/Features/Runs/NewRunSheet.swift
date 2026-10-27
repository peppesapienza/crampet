import CrampetDesignSystem
import CrampetFlows
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// Picks the flows of a run: every one to begin with, narrowed by hand or by a tag. The
/// environment and the device are the toolbar's, shown here as the line they make.
struct NewRunSheet: View {
  let model: ProjectWindowModel
  let flows: FlowsModel
  @State private var chosen: Set<FlowID>
  @Environment(\.dismiss) private var dismiss

  init(model: ProjectWindowModel, flows: FlowsModel) {
    self.model = model
    self.flows = flows
    _chosen = State(initialValue: Set(flows.rows.map(\.id)))
  }

  var body: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("New Run").font(.title2.weight(.semibold))
        Text(setupLine).font(.callout).foregroundStyle(.inkSubtle)
      }
      if !flows.tags.isEmpty {
        HStack(spacing: Space.sm) {
          ForEach(flows.tags, id: \.self) { tag in
            Button {
              toggle(tag)
            } label: {
              TagChip(tag, isSelected: isChosen(tag))
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(isChosen(tag) ? .isSelected : [])
          }
        }
      }
      flowList
      HStack(spacing: Space.sm) {
        Text("\(chosen.count) of \(flows.rows.count) flows")
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .monospacedDigit()
        Spacer(minLength: Space.md)
        Button("Cancel") { dismiss() }
          .buttonStyle(.crampet(.ghost))
          .keyboardShortcut(.cancelAction)
        Button("Run", systemImage: "play.fill") {
          start()
        }
        .buttonStyle(.crampet(.primary))
        .keyboardShortcut(.defaultAction)
        .disabled(chosen.isEmpty)
      }
    }
    .padding(Space.xl)
    .frame(width: 480, height: 520)
    .background(.canvas)
  }

  private var flowList: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return ScrollView {
      VStack(spacing: 0) {
        ForEach(flows.rows) { row in
          if row.id != flows.rows.first?.id {
            Rectangle().fill(.hairline).frame(height: Stroke.hairline)
          }
          Toggle(isOn: binding(for: row.id)) {
            VStack(alignment: .leading, spacing: Space.xxs) {
              Text(row.flow.name).foregroundStyle(.ink)
              Text(row.id.rawValue).font(.code).foregroundStyle(.inkSubtle)
            }
          }
          .toggleStyle(.checkbox)
          .padding(.horizontal, Space.md)
          .padding(.vertical, Space.sm)
          .frame(maxWidth: .infinity, alignment: .leading)
        }
      }
    }
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    .clipShape(shape)
  }

  /// `env local · iPhone 17`, as the toolbar's pickers have them.
  private var setupLine: String {
    let setup = model.runSetup
    return [setup.environment.map { "env \($0)" }, setup.deviceTitle].compactMap(\.self)
      .joined(separator: " · ")
  }

  private func binding(for id: FlowID) -> Binding<Bool> {
    Binding {
      chosen.contains(id)
    } set: { isOn in
      if isOn { chosen.insert(id) } else { chosen.remove(id) }
    }
  }

  private func flows(tagged tag: String) -> Set<FlowID> {
    Set(flows.rows.filter { $0.flow.tags.contains(tag) }.map(\.id))
  }

  /// Whether every flow with the tag is chosen.
  private func isChosen(_ tag: String) -> Bool {
    flows(tagged: tag).isSubset(of: chosen)
  }

  /// Chooses the tag's flows, or drops them when every one is chosen.
  private func toggle(_ tag: String) {
    let tagged = flows(tagged: tag)
    if isChosen(tag) {
      chosen.subtract(tagged)
    } else {
      chosen.formUnion(tagged)
    }
  }

  private func start() {
    let selected = flows.rows.map(\.id).filter(chosen.contains)
    dismiss()
    // The button's action is synchronous, and the run goes on once this sheet is gone.
    Task { await model.startRun(flows: selected.count == flows.rows.count ? [] : selected) }
  }
}
