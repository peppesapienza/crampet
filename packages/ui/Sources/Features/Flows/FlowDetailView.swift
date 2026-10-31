import CrampetDesignSystem
import CrampetFlows
import CrampetWorkspace
import SwiftUI

/// A flow in full: its header, then its steps or its YAML, which is also where it's edited.
struct FlowDetailView: View {
  enum Tab { case steps, yaml }

  let row: FlowRow
  let editor: FlowEditor
  @State private var tab = Tab.steps

  var body: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      FlowHeader(row: row)
      HStack(spacing: Space.sm) {
        TabPicker(selection: $tab, tabs: [(.steps, "Steps"), (.yaml, "YAML")])
        Spacer(minLength: Space.md)
        if editor.isDirty { StatusBadge("Edited", tone: .attention) }
        ForEach(row.flow.environments, id: \.self) { environment in
          Label(environment, systemImage: "server.rack")
            .font(.caption)
            .foregroundStyle(.inkMuted)
        }
        ForEach(row.flow.tags, id: \.self) { TagChip($0) }
      }
      switch tab {
      case .steps:
        ScrollView { StepList(steps: row.steps) }
      case .yaml:
        FlowYAMLEditor(editor: editor)
      }
    }
    .padding(Space.xl)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
}

/// The flow's name, id and intent, and what can be done with it.
private struct FlowHeader: View {
  let row: FlowRow

  var body: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text(row.flow.name).font(.title2.weight(.semibold))
        Text("\(Text(row.id.rawValue).font(.code))  ·  \(row.flow.intent)")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      // Disabled: the Maestro exporter doesn't exist yet, and Run Flow isn't wired to the window's
      // run (`ProjectWindowModel.startRun(flows:)`) yet.
      HStack(spacing: Space.sm) {
        Button("Export to Maestro") {}
          .buttonStyle(.crampet(.secondary))
          .disabled(true)
        Button("Run Flow", systemImage: "play.fill") {}
          .buttonStyle(.crampet(.primary))
          .disabled(true)
      }
    }
  }
}

private struct StepList: View {
  let steps: [StepRow]

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    VStack(spacing: 0) {
      ForEach(steps) { step in
        if step.id != steps.first?.id {
          Rectangle().fill(.hairline).frame(height: Stroke.hairline)
        }
        StepRowView(step: step)
      }
    }
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}

private struct StepRowView: View {
  let step: StepRow

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      Text(step.id.rawValue)
        .font(.code)
        .foregroundStyle(.inkSubtle)
        .frame(width: 34, alignment: .leading)
      VStack(alignment: .leading, spacing: Space.xs) {
        Text(step.intent).foregroundStyle(.ink)
        HStack(spacing: Space.sm) {
          Text(step.action).font(.code).foregroundStyle(.glacier)
          if let selector = step.selector { CodeChip(selector) }
          if let detail = step.detail { CodeChip(detail, isValue: true) }
        }
        ForEach(step.fallbacks, id: \.self) { fallback in
          HStack(spacing: Space.sm) {
            Text("fallback").font(.code).foregroundStyle(.inkSubtle)
            CodeChip(fallback)
          }
        }
        if let note = step.note {
          Text(note).font(.caption).foregroundStyle(.inkSubtle)
        }
      }
      .textSelection(.enabled)
      Spacer(minLength: Space.md)
      HStack(spacing: Space.sm) {
        if step.isOptional { StatusBadge("optional", tone: .neutral) }
        if step.isLocked {
          StatusBadge("locked", systemImage: "lock.fill", tone: .neutral)
            .help("Locked: a heal can't change this step")
        }
        if let grade = step.grade { SelectorGradeBadge(grade.badge) }
      }
    }
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.md)
  }
}

/// A selector or a value as a flow file writes it, in a quiet code pill.
struct CodeChip: View {
  let text: String
  let isValue: Bool

  init(_ text: String, isValue: Bool = false) {
    self.text = text
    self.isValue = isValue
  }

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.badge, style: .continuous)
    Text(text)
      .font(.code)
      .foregroundStyle(isValue ? .glacier : .inkMuted)
      .lineLimit(1)
      .truncationMode(.middle)
      .padding(.horizontal, Space.xs + Space.xxs)
      .background(.canvas, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}

/// The flow file's text. Saving writes the canonical form, so comments aren't kept (O4).
private struct FlowYAMLEditor: View {
  @Bindable var editor: FlowEditor
  /// The text with its YAML coloured. The editor's text is the source; this follows it, and edits
  /// here go back to it with the colours redone in place, which keeps the selection.
  @State private var highlighted = AttributedString()

  var body: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
      TextEditor(text: $highlighted)
        .font(.code)
        .foregroundStyle(.inkMuted)
        .autocorrectionDisabled()
        .scrollContentBackground(.hidden)
        .disabled(editor.isSaving)
        .padding(Space.sm)
        .background(.surface, in: shape)
        .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
        .onChange(of: editor.text, initial: true) { _, text in
          if String(highlighted.characters) != text {
            highlighted = YAMLSyntax.highlighted(text)
          }
        }
        .onChange(of: highlighted) { _, edited in
          let text = String(edited.characters)
          guard text != editor.text else { return }
          editor.text = text
          YAMLSyntax.highlight(&highlighted)
        }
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
