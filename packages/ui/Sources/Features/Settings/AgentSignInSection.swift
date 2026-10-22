import AppKit
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// Settings' sign-in and `claude` sections: a Claude account (ADR-0012) or an API key, and where
/// Claude Code is.
struct AgentSignInSection: View {
  @Bindable var model: AgentSignInModel

  var body: some View {
    Group {
      Section {
        LabeledContent("Using") { credentialBadge }
        claudeAccount
        apiKey
        test
      } header: {
        Text("Agents")
      } footer: {
        Text(
          """
          Agents run on Claude Code. An API key takes priority over the Claude account; \
          remove it to use the account again. The account is separate from your own \
          `claude` sign-in.
          """
        )
      }
      Section("Claude Code") { claudeCode }
    }
    .task { await model.refresh() }
    .onDisappear { model.discardDraft() }
    .alert(
      "Can't Change This Setting", isPresented: isShowingFailure, presenting: model.failure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure.hint.map { "\(failure.message)\n\n\($0)" } ?? failure.message)
    }
  }

  // MARK: - Credential

  @ViewBuilder private var credentialBadge: some View {
    switch model.state?.credential {
    case .apiKey(.keychain): StatusBadge("API key (Keychain)", tone: .pass)
    case .apiKey(.environment): StatusBadge("API key (ANTHROPIC_API_KEY)", tone: .pass)
    case .claudeLogin: StatusBadge("Claude account", tone: .pass)
    case .some(.missing): StatusBadge("Not signed in", tone: .attention)
    case nil: ProgressView().controlSize(.small)
    }
  }

  private var claudeAccount: some View {
    LabeledContent("Claude account") {
      HStack(spacing: Space.sm) {
        if model.isSigningIn {
          ProgressView().controlSize(.small)
          Text("Finish signing in in your browser")
            .foregroundStyle(.inkMuted)
          Button("Cancel", action: model.cancelSignIn)
            .buttonStyle(.crampet(.ghost))
        } else {
          switch model.state?.login {
          case .signedIn(let method):
            Text(method.map { "Signed in (\($0))" } ?? "Signed in")
              .foregroundStyle(.inkMuted)
            // A login that has expired still reads as signed in (ADR-0012), so it can be redone.
            Button("Sign In Again…") { run { await model.signInWithClaude() } }
              .buttonStyle(.crampet(.secondary))
            Button("Sign Out") { run { await model.signOutOfClaude() } }
              .buttonStyle(.crampet(.secondary))
          case .signedOut:
            Button("Sign in with Claude…") { run { await model.signInWithClaude() } }
              .buttonStyle(.crampet(.secondary))
          case .unknown, nil:
            Text("Needs Claude Code")
              .foregroundStyle(.inkMuted)
          }
        }
      }
      .controlSize(.small)
    }
  }

  private var apiKey: some View {
    LabeledContent("API key") {
      VStack(alignment: .trailing, spacing: Space.xs) {
        if model.state?.hasStoredKey == true {
          HStack(spacing: Space.sm) {
            Text("Saved in the Keychain")
              .foregroundStyle(.inkMuted)
            Button("Remove") { run { await model.removeAPIKey() } }
              .buttonStyle(.crampet(.secondary))
              .controlSize(.small)
          }
        } else {
          HStack(spacing: Space.sm) {
            SecureField("sk-ant-…", text: $model.apiKeyDraft)
              .textFieldStyle(.crampet)
              .onSubmit { run { await model.saveAPIKey() } }
            Button("Save") { run { await model.saveAPIKey() } }
              .buttonStyle(.crampet(.secondary))
              .controlSize(.small)
              .disabled(!model.canSaveAPIKey)
          }
        }
        if let problem = model.state?.keychainProblem {
          Text(problem.message)
            .font(.caption)
            .foregroundStyle(.fail)
            .multilineTextAlignment(.trailing)
        }
        if model.state?.apiKey == .environment {
          Text("ANTHROPIC_API_KEY is set in the environment and is used first.")
            .font(.caption)
            .foregroundStyle(.inkMuted)
        }
      }
    }
  }

  private var test: some View {
    LabeledContent("Test") {
      VStack(alignment: .trailing, spacing: Space.xs) {
        HStack(spacing: Space.sm) {
          if model.isTesting { ProgressView().controlSize(.small) }
          Button("Send a Test Request") { run { await model.test() } }
            .buttonStyle(.crampet(.secondary))
            .controlSize(.small)
            .disabled(model.isTesting || !model.canTest)
        }
        switch model.testOutcome {
        case .passed:
          Text("Claude answered.")
            .font(.caption)
            .foregroundStyle(.pass)
        case .failed(let error):
          Text(error.hint.map { "\(error.message). \($0)" } ?? error.message)
            .font(.caption)
            .foregroundStyle(.fail)
            .multilineTextAlignment(.trailing)
            .textSelection(.enabled)
        case nil:
          EmptyView()
        }
      }
    }
  }

  // MARK: - Claude Code

  @ViewBuilder private var claudeCode: some View {
    if let state = model.state {
      switch state.claude {
      case .success(let claude):
        LabeledContent(claude.version.map { "Claude Code \($0)" } ?? "Claude Code") {
          Text(claude.executable.path(percentEncoded: false))
            .foregroundStyle(.inkMuted)
            .lineLimit(1)
            .truncationMode(.middle)
            .textSelection(.enabled)
        }
      case .failure(let error):
        LabeledContent("Claude Code") {
          VStack(alignment: .trailing, spacing: Space.xs) {
            Text(error.message)
              .foregroundStyle(.fail)
            if let hint = error.hint {
              Text(hint)
                .font(.caption)
                .foregroundStyle(.inkMuted)
            }
          }
          .multilineTextAlignment(.trailing)
          .textSelection(.enabled)
        }
      }
      LabeledContent("Path") {
        HStack(spacing: Space.sm) {
          Text(
            state.claudePath.map { $0.path(percentEncoded: false) } ?? "Found on PATH"
          )
          .foregroundStyle(.inkMuted)
          .lineLimit(1)
          .truncationMode(.middle)
          Button("Choose…", action: chooseClaude)
            .buttonStyle(.crampet(.secondary))
          if state.claudePath != nil {
            Button("Use PATH") { run { await model.setClaudePath(nil) } }
              .buttonStyle(.crampet(.ghost))
          }
        }
        .controlSize(.small)
      }
    }
  }

  private func chooseClaude() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.showsHiddenFiles = true
    panel.message = "Choose the claude executable, usually ~/.local/bin/claude."
    panel.prompt = "Choose"
    guard panel.runModal() == .OK, let path = panel.url else { return }
    run { await model.setClaudePath(path) }
  }

  // A button's action is synchronous, and the model's actions are async. The model owns the work,
  // so nothing here needs to outlive the view or be cancelled with it.
  private func run(_ action: @escaping () async -> Void) {
    Task { await action() }
  }

  private var isShowingFailure: Binding<Bool> {
    Binding(get: { model.failure != nil }, set: { if !$0 { model.failure = nil } })
  }
}
