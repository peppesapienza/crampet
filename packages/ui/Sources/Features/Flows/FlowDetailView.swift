import CrampetDesignSystem
import CrampetFlows
import CrampetWorkspace
import SwiftUI

/// A flow in full: its header, then its steps or its YAML, which is also where it's edited.
struct FlowDetailView: View {
  enum Tab: String, CaseIterable {
    case steps = "Steps"
    case yaml = "YAML"
  }

  let row: FlowRow
  let editor: FlowEditor
  @State private var tab = Tab.steps

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      FlowHeader(row: row, isEdited: editor.isDirty)
      Picker("View", selection: $tab) {
        ForEach(Tab.allCases, id: \.self) { Text($0.rawValue).tag($0) }
      }
      .pickerStyle(.segmented)
      .labelsHidden()
      .fixedSize()
      switch tab {
      case .steps:
        StepList(steps: row.steps)
      case .yaml:
        FlowYAMLEditor(editor: editor)
      }
    }
    .padding(Space.lg)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .navigationTitle(row.flow.name)
  }
}

private struct FlowHeader: View {
  let row: FlowRow
  let isEdited: Bool

  var body: some View {
    Panel {
      VStack(alignment: .leading, spacing: Space.sm) {
        HStack(alignment: .firstTextBaseline, spacing: Space.md) {
          Text(row.flow.name).font(.title2.weight(.semibold))
          Text(row.id.rawValue).font(.code).foregroundStyle(.inkSubtle)
          Spacer()
          if isEdited { StatusBadge("Edited", tone: .attention) }
          LastResultCell(result: row.lastResult)
        }
        Text(row.flow.intent).foregroundStyle(.inkMuted)
        HStack(spacing: Space.xs) {
          ForEach(row.flow.tags, id: \.self) { TagChip($0) }
          ForEach(row.flow.environments, id: \.self) { environment in
            Label(environment, systemImage: "server.rack")
              .font(.caption)
              .foregroundStyle(.inkMuted)
              .padding(.leading, Space.xs)
          }
        }
      }
    }
  }
}

private struct StepList: View {
  let steps: [StepRow]

  var body: some View {
    ScrollView {
      Panel {
        VStack(alignment: .leading, spacing: Space.md) {
          ForEach(steps) { step in
            StepRowView(step: step)
            if step.id != steps.last?.id {
              Rectangle().fill(.hairline).frame(height: Stroke.hairline)
            }
          }
        }
      }
    }
  }
}

private struct StepRowView: View {
  let step: StepRow

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      Text(step.id.rawValue)
        .font(.code)
        .foregroundStyle(.inkSubtle)
        .frame(width: 36, alignment: .leading)
      VStack(alignment: .leading, spacing: Space.xs) {
        HStack(spacing: Space.sm) {
          Text(step.intent)
          if step.isLocked {
            Image(systemName: "lock.fill")
              .imageScale(.small)
              .foregroundStyle(.inkMuted)
              .help("Locked: a heal can't change this step")
              .accessibilityLabel("Locked")
          }
          if step.isOptional { TagChip("optional") }
        }
        Group {
          Text(step.action).foregroundStyle(.glacier)
            + Text(step.selector.map { "  \($0)" } ?? "").foregroundStyle(.inkMuted)
          if let detail = step.detail {
            Text(detail).foregroundStyle(.inkMuted)
          }
          ForEach(step.fallbacks, id: \.self) { fallback in
            Text("fallback  \(fallback)").foregroundStyle(.inkSubtle)
          }
        }
        .font(.code)
        .textSelection(.enabled)
        if let note = step.note {
          Text(note).font(.caption).foregroundStyle(.inkSubtle)
        }
      }
      Spacer(minLength: Space.md)
      if let grade = step.grade { SelectorGradeBadge(grade.badge) }
    }
  }
}

/// The flow file's text. Saving writes the canonical form, so comments aren't kept (O4).
private struct FlowYAMLEditor: View {
  @Bindable var editor: FlowEditor

  var body: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
      TextEditor(text: $editor.text)
        .font(.code)
        .autocorrectionDisabled()
        .scrollContentBackground(.hidden)
        .disabled(editor.isSaving)
        .padding(Space.sm)
        .background(.surface, in: shape)
        .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
        .task(id: editor.text) { await editor.checkAfterEditing() }
      HStack(spacing: Space.sm) {
        if let problem = editor.problem {
          Label {
            Text(problem.message).lineLimit(3)
          } icon: {
            Image(systemName: "exclamationmark.triangle.fill")
          }
          .font(.callout)
          .foregroundStyle(.fail)
          .textSelection(.enabled)
        } else if editor.isDirty {
          Text("Saved in canonical form; comments aren't kept.")
            .font(.caption)
            .foregroundStyle(.inkSubtle)
        }
        Spacer()
        Button("Revert") { editor.revert() }
          .buttonStyle(.crampet(.ghost))
          .disabled(!editor.isDirty || editor.isSaving)
        Button("Save") { Task { await editor.save() } }
          .buttonStyle(.crampet(.primary))
          .keyboardShortcut("s")
          .disabled(!editor.canSave)
      }
    }
  }
}
