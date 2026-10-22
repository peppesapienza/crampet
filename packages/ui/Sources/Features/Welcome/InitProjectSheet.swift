import CrampetDesignSystem
import CrampetPrimitives
import CrampetProjects
import CrampetWorkspace
import SwiftUI

/// The init wizard: what Crampet found in the folder, the app to test, then `.crampet/` written.
struct InitProjectSheet: View {
  let model: InitProjectModel
  let finished: (CheckoutReference) -> Void

  @Environment(\.dismiss) private var dismiss

  var body: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("Set Up \(model.name)").font(.title2.weight(.semibold)).foregroundStyle(.ink)
        Text(model.folder.path(percentEncoded: false))
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
          .truncationMode(.head)
      }
      content
      HStack {
        Spacer()
        Button("Cancel") { dismiss() }
          .buttonStyle(.crampet(.ghost))
          .keyboardShortcut(.cancelAction)
        Button("Set Up Project") { create() }
          .buttonStyle(.crampet(.primary))
          .keyboardShortcut(.defaultAction)
          .disabled(!model.canCreate)
      }
    }
    .controlSize(.large)
    .padding(Space.xl)
    .frame(width: 520)
    .background(.canvas)
    .task { await model.inspect() }
  }

  @ViewBuilder private var content: some View {
    if let descriptor = model.descriptor {
      detection(descriptor)
    } else if let failure = model.failure {
      VStack(alignment: .leading, spacing: Space.md) {
        failureLabel(failure)
        Button("Try Again") { Task { await model.inspect() } }
          .buttonStyle(.crampet(.secondary))
      }
    } else {
      HStack(spacing: Space.md) {
        ProgressView().controlSize(.small)
        Text("Looking at the project. Xcode lists its schemes, which takes a few seconds.")
          .foregroundStyle(.inkMuted)
      }
    }
  }

  private func detection(_ descriptor: ProjectDescriptor) -> some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      HStack(spacing: Space.sm) {
        Text("Found").foregroundStyle(.inkMuted)
        StatusBadge(descriptor.kind.title, tone: model.unsupported == nil ? .pass : .fail)
      }
      evidence(descriptor)
      if let unsupported = model.unsupported {
        failureLabel(unsupported)
      } else {
        targets(descriptor)
      }
      if let failure = model.failure { failureLabel(failure) }
    }
  }

  private func evidence(_ descriptor: ProjectDescriptor) -> some View {
    VStack(alignment: .leading, spacing: Space.xs) {
      ForEach(descriptor.evidence, id: \.self) { line in
        Text(line)
          .font(.caption.monospaced())
          .foregroundStyle(.inkMuted)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
    }
    .padding(Space.md)
    .background(
      .surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    )
  }

  private func targets(_ descriptor: ProjectDescriptor) -> some View {
    @Bindable var model = model
    return VStack(alignment: .leading, spacing: Space.sm) {
      Text(descriptor.targets.count == 1 ? "The app to test" : "Choose the app to test")
        .font(.headline)
        .foregroundStyle(.ink)
      Picker("App", selection: $model.selectedTarget) {
        ForEach(descriptor.targets, id: \.self) { target in
          Text(target.title).tag(Optional(target))
        }
      }
      .labelsHidden()
      .pickerStyle(.radioGroup)
      .disabled(model.phase == .creating)
      Text(
        """
        Writes .crampet/ with a new project id, the app and the newest iPhone simulator pinned. \
        Commit it: the id names the project on every clone and CI runner.
        """
      )
      .font(.caption)
      .foregroundStyle(.inkMuted)
    }
  }

  private func failureLabel(_ error: CrampetError) -> some View {
    VStack(alignment: .leading, spacing: Space.xs) {
      Label(error.message, systemImage: "exclamationmark.triangle")
        .foregroundStyle(.fail)
      if let hint = error.hint {
        Text(hint).font(.callout).foregroundStyle(.inkMuted)
      }
    }
    .textSelection(.enabled)
  }

  private func create() {
    Task {
      if let checkout = await model.create() { finished(checkout) }
    }
  }
}

extension AppTarget {
  fileprivate var title: String {
    switch self {
    case .ios(let ios): "\(ios.scheme) · \(ios.bundleID) · \(ios.container.path)"
    }
  }
}

extension ProjectKind {
  fileprivate var title: String {
    switch self {
    case .iosNative: "Native iOS app"
    case .reactNative: "React Native app"
    case .expo: "Expo app"
    case .flutter: "Flutter app"
    case .androidNative: "Android app"
    case .web: "Web app"
    case .unknown: "No Xcode project"
    }
  }
}
