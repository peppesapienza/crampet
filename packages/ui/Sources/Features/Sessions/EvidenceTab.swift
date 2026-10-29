import AppKit
import CrampetDesignSystem
import CrampetWorkspace
import QuickLook
import SwiftUI

/// A session's evidence (D26, D30): where each flow that didn't pass stopped, then every file the
/// run wrote, grouped by flow. The inspector previews the chosen one; Space opens Quick Look.
struct EvidenceTab: View {
  @Bindable var model: EvidenceModel
  let run: RunViewState

  var body: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      switch model.phase {
      case .loading:
        ProgressView().frame(maxWidth: .infinity)
      case .failed(let error):
        Panel { FailureMessage(title: "Can't Read the Evidence", text: error.message) }
      case .loaded:
        if run.running != nil, !run.phase.isTerminal {
          Text("A flow's files are written when it finishes.")
            .font(.callout)
            .foregroundStyle(.inkSubtle)
        }
        ForEach(model.stops, id: \.flowID) { stop in
          StopPanel(stop: stop, model: model, run: run)
        }
        FilesPanel(model: model, run: run)
      }
    }
    .task(id: model.selection) { await model.loadPreview(in: run) }
    .quickLookPreview($model.quickLook)
    .sheet(item: $model.comparison) { comparison in
      SnapshotComparisonView(
        comparison: comparison, name: run.name(of: comparison.flowID) ?? comparison.flowID.rawValue)
    }
    .alert(
      "Can't Compare with the Last Green Run",
      isPresented: Binding(
        get: { model.comparisonFailure != nil }, set: { if !$0 { model.comparisonFailure = nil } }),
      presenting: model.comparisonFailure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure)
    }
  }
}

/// Where a flow stopped: its screen, the step and its error, what the screen held nearest to what
/// the step looked for, and the last run that passed it.
private struct StopPanel: View {
  let stop: EvidenceModel.Stop
  let model: EvidenceModel
  let run: RunViewState

  var body: some View {
    TitledPanel(
      title: Text(
        "\(Image(systemName: "xmark.octagon")) Where It Stopped · \(run.name(of: stop.flowID) ?? stop.flowID.rawValue)"
      )
    ) {
      HStack(spacing: Space.sm) {
        if let step = stop.step { Text(step.description).font(.code) }
        if stop.canCompare {
          Button("Compare with Last Green", systemImage: "rectangle.split.2x1") {
            // A button's action is synchronous; the comparison reads the green run's snapshot.
            Task { await model.compare(stop, in: run) }
          }
          .buttonStyle(.crampet(.ghost))
          .help("Show this screen beside the same step's in the last run that passed")
        }
      }
    } content: {
      HStack(alignment: .top, spacing: Space.lg) {
        if let screenshot = stop.screenshot {
          Button {
            model.reveal(screenshot)
            model.toggleQuickLook()
          } label: {
            EvidenceImage(url: screenshot.url).frame(width: 150)
          }
          .buttonStyle(.plain)
          .help("Quick Look \(screenshot.name)")
        }
        VStack(alignment: .leading, spacing: Space.md) {
          if let definition = stop.definition {
            VStack(alignment: .leading, spacing: Space.xs) {
              Text(definition.intent).font(.headline).foregroundStyle(.ink)
              HStack(spacing: Space.sm) {
                Text(definition.action).font(.code).foregroundStyle(.glacier)
                if let selector = definition.selector { CodeChip(selector) }
                if let detail = definition.detail { CodeChip(detail, isValue: true) }
              }
            }
          }
          if let error = stop.error {
            Text(error.message)
              .font(.callout)
              .foregroundStyle(.fail)
              .textSelection(.enabled)
          }
          if !stop.nearest.isEmpty {
            VStack(alignment: .leading, spacing: Space.xs) {
              Text("Nearest Elements").font(.caption.weight(.medium)).foregroundStyle(.inkSubtle)
              ForEach(stop.nearest, id: \.self) { candidate in
                HStack(spacing: Space.sm) {
                  Text(candidate.title).font(.code).foregroundStyle(.ink)
                  Spacer(minLength: Space.sm)
                  Text(candidate.likenesses.map(\.title).joined(separator: " · "))
                    .font(.caption)
                    .foregroundStyle(.inkSubtle)
                }
                .padding(.horizontal, Space.sm)
                .padding(.vertical, Space.xs)
                .background(.canvas, in: .rect(cornerRadius: Radius.control))
              }
            }
          }
          Group {
            if let green = stop.lastGreen {
              Text("Last passed \(green.finishedAt, format: .relative(presentation: .named))")
            } else {
              Text("No earlier run passed this flow, so there's nothing to compare with.")
            }
          }
          .font(.callout)
          .foregroundStyle(.inkSubtle)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
      }
      .padding(Space.md + Space.xxs)
    }
  }
}

/// Every file of the session, grouped by flow, with filters by kind and a search.
private struct FilesPanel: View {
  @Bindable var model: EvidenceModel
  let run: RunViewState
  @FocusState private var isFocused: Bool

  var body: some View {
    let groups = model.groups(in: run)
    TitledPanel(title: Text("Files")) {
      FileTally(count: model.count, bytes: model.bytes)
    } content: {
      HStack(spacing: Space.md) {
        TabPicker(selection: $model.kind, tabs: tabs)
        Spacer(minLength: Space.md)
        TextField("Flow, step or intent", text: $model.query)
          .textFieldStyle(.crampet)
          .frame(maxWidth: 220)
      }
      .padding(.horizontal, Space.md + Space.xxs)
      .padding(.vertical, Space.sm)
      HairlineDivider()
      if groups.isEmpty {
        Text(model.count == 0 ? "The session hasn't written any evidence yet." : "No file matches.")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
          .padding(Space.md + Space.xxs)
      }
      VStack(spacing: 0) {
        ForEach(groups) { group in
          GroupLine(group: group, name: name(of: group), isFolded: model.isFolded(group)) {
            model.toggle(group)
          }
          if !model.isFolded(group) {
            ForEach(group.items) { item in
              HairlineDivider()
              FileLine(item: item, model: model) { isFocused = true }
            }
          }
          if group.id != groups.last?.id { HairlineDivider() }
        }
      }
      .focusable()
      .focused($isFocused)
      .focusEffectDisabled()
      .onKeyPress(.downArrow) {
        model.moveSelection(by: 1, in: run)
        return .handled
      }
      .onKeyPress(.upArrow) {
        model.moveSelection(by: -1, in: run)
        return .handled
      }
      .onKeyPress(.space) {
        model.toggleQuickLook()
        return .handled
      }
    }
  }

  private var tabs: [(value: EvidenceItem.Kind?, title: LocalizedStringKey)] {
    [(nil, "All \(model.count)")]
      + EvidenceItem.Kind.allCases.compactMap { kind in
        let count = model.count(of: kind)
        return count == 0 ? nil : (kind, "\(kind.title) \(count)")
      }
  }

  private func name(of group: EvidenceGroup) -> String {
    guard let flow = group.flowID else { return String(localized: "Session") }
    return run.name(of: flow) ?? flow.rawValue
  }
}

/// A flow's group: its status, name and folder, how much it holds; clicking folds it.
private struct GroupLine: View {
  let group: EvidenceGroup
  let name: String
  let isFolded: Bool
  let toggle: () -> Void

  var body: some View {
    Button(action: toggle) {
      HStack(spacing: Space.md) {
        Image(systemName: "chevron.down")
          .font(.caption.weight(.semibold))
          .foregroundStyle(.inkSubtle)
          .rotationEffect(.degrees(isFolded ? -90 : 0))
        StatusDot(group.status?.tone ?? .neutral)
        Text(name).foregroundStyle(.ink)
        if !group.id.isEmpty { Text(group.id).font(.code).foregroundStyle(.inkSubtle) }
        Spacer(minLength: Space.md)
        FileTally(count: group.items.count, bytes: group.bytes)
          .font(.code)
          .foregroundStyle(.inkSubtle)
      }
      .lineLimit(1)
      .padding(.horizontal, Space.md + Space.xxs)
      .padding(.vertical, Space.sm)
      .background(.raised)
      .contentShape(.rect)
    }
    .buttonStyle(.plain)
    .accessibilityValue(isFolded ? "Folded" : "Unfolded")
  }
}

/// A file: its kind, step and intent, its name and size. Double-click opens it.
private struct FileLine: View {
  let item: EvidenceItem
  let model: EvidenceModel
  let focus: () -> Void
  @Environment(\.openURL) private var openURL
  @State private var isHovered = false

  var body: some View {
    let isSelected = model.selection == item.id
    HStack(spacing: Space.md) {
      Image(systemName: item.kind.systemImage)
        .foregroundStyle(item.isDivergence ? .fail : .inkSubtle)
        .frame(width: 16)
      Text(item.stepTitle ?? "—")
        .font(.code)
        .foregroundStyle(.inkMuted)
        .frame(width: 64, alignment: .leading)
      Text(item.intent ?? (item.flowID == nil ? item.name : ""))
        .foregroundStyle(.ink)
        .frame(maxWidth: .infinity, alignment: .leading)
      Text(item.name).font(.code).foregroundStyle(.inkSubtle)
      item.size
        .font(.code)
        .foregroundStyle(.inkSubtle)
        .monospacedDigit()
        .frame(width: 64, alignment: .trailing)
    }
    .lineLimit(1)
    .truncationMode(.middle)
    .padding(.leading, Space.xl + Space.md)
    .padding(.trailing, Space.md + Space.xxs)
    .padding(.vertical, Space.xs + Space.xxs)
    .background(isSelected ? Color.glacier.wash : isHovered ? .raised.opacity(0.6) : .clear)
    .overlay(alignment: .leading) {
      if isSelected { Rectangle().fill(.glacier).frame(width: 2) }
    }
    .contentShape(.rect)
    .onHover { isHovered = $0 }
    .onTapGesture(count: 2) { openURL(item.url) }
    .onTapGesture {
      model.selection = item.id
      focus()
    }
    .contextMenu {
      Button("Quick Look", systemImage: "eye") {
        model.selection = item.id
        model.quickLook = item.url
      }
      Button("Open", systemImage: "arrow.up.forward.app") { openURL(item.url) }
      Button("Show in Finder", systemImage: "folder") { item.revealInFinder() }
      Button("Copy Path", systemImage: "doc.on.doc") { item.copyPath() }
    }
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(isSelected ? [.isSelected, .isButton] : .isButton)
  }
}

/// `3 files · 1.2 MB`.
private struct FileTally: View {
  let count: Int
  let bytes: Int

  var body: some View {
    HStack(spacing: Space.xs) {
      Text("\(count) \(count == 1 ? "file" : "files")")
      Text("·")
      Text(Int64(bytes), format: .byteCount(style: .file))
    }
    .monospacedDigit()
  }
}

/// A screenshot from the session's folder, in the shape of the glass.
struct EvidenceImage: View {
  let url: URL
  @State private var image: (data: Data, size: CGSize)?

  var body: some View {
    Group {
      if let image {
        DeviceFrame(jpeg: image.data, pixelSize: image.size)
      } else {
        RoundedRectangle(cornerRadius: Radius.sheet).fill(.raised).aspectRatio(
          DeviceFrame.defaultAspectRatio, contentMode: .fit)
      }
    }
    .task(id: url) { image = await Self.load(url) }
  }

  @concurrent private static func load(_ url: URL) async -> (data: Data, size: CGSize)? {
    guard let data = try? Data(contentsOf: url), let picture = NSImage(data: data),
      let pixels = picture.representations.first
    else { return nil }
    return (data, CGSize(width: pixels.pixelsWide, height: pixels.pixelsHigh))
  }
}
