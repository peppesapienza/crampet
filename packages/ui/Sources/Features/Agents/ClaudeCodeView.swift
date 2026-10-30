import AppKit
import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// Claude Code's page on the Agents screen (ADR-0017): the sign-in order, the login's directory,
/// the `claude` program, and the agents' variables.
struct ClaudeCodeView: View {
  @Bindable var model: AgentSignInModel
  @State private var tab = Tab.signIn

  enum Tab: Hashable {
    case signIn
    case variables
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Space.lg) {
        header
        TabPicker(
          selection: $tab,
          tabs: [(.signIn, "Sign-in"), (.variables, "Environment variables")])
        switch tab {
        case .signIn: SignInTab(model: model, showVariables: { tab = .variables })
        case .variables: VariablesTab(model: model)
        }
      }
      .padding(Space.xl)
      .frame(maxWidth: 760, alignment: .leading)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .navigationTitle("Claude Code")
    // The Agents screen read it as it opened; "Check Again" reads it all again.
    .task { if model.state == nil { await model.refresh() } }
    .onDisappear { model.discardDraft() }
    .alert(
      "Can't Change This Setting", isPresented: isShowingFailure, presenting: model.failure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure.hint.map { "\(failure.message)\n\n\($0)" } ?? failure.message)
    }
  }

  private var header: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        HStack(spacing: Space.sm) {
          Text("Claude Code").font(.title2.weight(.semibold))
          CredentialBadge(credential: model.state?.credential)
        }
        Text(programLine)
          .font(.code)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
          .truncationMode(.middle)
      }
      Spacer(minLength: Space.md)
      VStack(alignment: .trailing, spacing: Space.xs) {
        HStack(spacing: Space.sm) {
          if model.isTesting { ProgressView().controlSize(.small) }
          Button("Check Again") { run { await model.checkAgain() } }
            .buttonStyle(.crampet(.secondary))
          Button("Send a Test Request") { run { await model.test() } }
            .buttonStyle(.crampet(.secondary))
            .disabled(model.isTesting || !model.canTest)
        }
        TestOutcomeText(outcome: model.testOutcome, credential: model.state?.credential)
      }
    }
  }

  private var programLine: String {
    switch model.state?.claude {
    case .success(let claude):
      "claude \(claude.version ?? "") · \(claude.executable.path(percentEncoded: false))"
    case .failure(let error): error.message
    case nil: "Checking…"
    }
  }

  private var isShowingFailure: Binding<Bool> {
    Binding(get: { model.failure != nil }, set: { if !$0 { model.failure = nil } })
  }
}

// MARK: - Sign-in

private struct SignInTab: View {
  @Bindable var model: AgentSignInModel
  let showVariables: () -> Void

  var body: some View {
    let state = model.state
    let rank = state?.credential.rank
    AgentsSection("Sign-in order", detail: "The first one set up is used") {
      OrderRow(rank: 1, inUse: rank) {
        Text("Environment variables")
      } detail: {
        Text(state?.variablesSummary ?? " ")
      } actions: {
        Button("Edit Variables…", action: showVariables)
          .buttonStyle(.crampet(.secondary))
      }
      HairlineDivider()
      OrderRow(rank: 2, inUse: rank) {
        Text("API key")
      } detail: {
        if let problem = state?.keychainProblem {
          Text(problem.message).foregroundStyle(.fail)
        } else {
          Text(
            state?.hasStoredKey == true
              ? "Saved in the Keychain" : "Pay per token, saved in the Keychain")
        }
      } actions: {
        if state?.hasStoredKey == true {
          Button("Remove") { run { await model.removeAPIKey() } }
            .buttonStyle(.crampet(.ghost))
        } else {
          SecureField("sk-ant-…", text: $model.apiKeyDraft)
            .textFieldStyle(.crampet)
            .frame(width: 180)
            .onSubmit { run { await model.saveAPIKey() } }
          Button("Save") { run { await model.saveAPIKey() } }
            .buttonStyle(.crampet(.secondary))
            .disabled(!model.canSaveAPIKey)
        }
      }
      HairlineDivider()
      OrderRow(rank: 3, inUse: rank) {
        Text("Claude account")
      } detail: {
        Text(state?.accountSummary ?? " ")
      } actions: {
        accountActions(state?.login)
      }
    }
    LoginDirectorySection(model: model)
    if let command = model.loginCommand {
      AgentsSection("From Terminal", detail: "Crampet notices a sign-in made there") {
        HStack(spacing: Space.md) {
          Image(systemName: "terminal").foregroundStyle(.inkSubtle)
          CopyableValue(command, truncation: .head)
            .font(.code)
        }
        .padding(.horizontal, Space.lg)
        .padding(.vertical, Space.md)
      }
    }
    ClaudeProgramSection(model: model)
  }

  @ViewBuilder private func accountActions(_ login: AgentSignIn.Login?) -> some View {
    if model.isSigningIn {
      ProgressView().controlSize(.small)
      Text("Finish in your browser").font(.callout).foregroundStyle(.inkMuted)
      Button("Cancel", action: model.cancelSignIn)
        .buttonStyle(.crampet(.ghost))
    } else {
      switch login {
      case .signedIn:
        // A login that has expired still reads as signed in (ADR-0012), so it can be redone.
        Button("Sign In Again…") { run { await model.signInWithClaude() } }
          .buttonStyle(.crampet(.secondary))
        Button("Sign Out") { run { await model.signOutOfClaude() } }
          .buttonStyle(.crampet(.ghost))
      case .signedOut:
        Button("Sign In with Claude…") { run { await model.signInWithClaude() } }
          .buttonStyle(.crampet(.primary))
      case .unknown, nil:
        EmptyView()
      }
    }
  }
}

/// One step of the sign-in order: its rank, what it is, how it stands, and its actions. The step
/// in use is marked; the ones after it are dimmed, since they aren't used.
private struct OrderRow<Title: View, Detail: View, Actions: View>: View {
  let rank: Int
  let inUse: Int?
  @ViewBuilder let title: Title
  @ViewBuilder let detail: Detail
  @ViewBuilder let actions: Actions

  var body: some View {
    let isInUse = rank == inUse
    HStack(spacing: Space.md) {
      Text("\(rank)")
        .font(.caption.monospaced().weight(.semibold))
        .foregroundStyle(isInUse ? .pass : .inkSubtle)
        .frame(width: Space.lg + Space.xs, height: Space.lg + Space.xs)
        .background(
          isInUse ? Color.pass.opacity(0.14) : .raised,
          in: RoundedRectangle(cornerRadius: Radius.badge, style: .continuous))
      VStack(alignment: .leading, spacing: Space.xxs) {
        HStack(spacing: Space.sm) {
          title.foregroundStyle(.ink)
          if isInUse { StatusBadge("In use", tone: .pass) }
        }
        detail.font(.caption).foregroundStyle(.inkSubtle).lineLimit(2)
      }
      Spacer(minLength: Space.md)
      HStack(spacing: Space.sm) { actions }
        .controlSize(.small)
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .background(isInUse ? Color.pass.opacity(0.06) : .clear)
    .opacity(inUse.map { rank > $0 } == true ? 0.55 : 1)
  }
}

/// `CLAUDE_CONFIG_DIR`: the user's own `~/.claude` by default, or a directory of its own
/// (ADR-0017).
private struct LoginDirectorySection: View {
  @Bindable var model: AgentSignInModel

  var body: some View {
    let directory = model.state?.configDirectory
    AgentsSection("Claude login", detail: "CLAUDE_CONFIG_DIR") {
      DirectoryChoice(isSelected: directory == nil) {
        run { await model.setConfigDirectory(nil) }
      } title: {
        Text("My Claude Code login ") + Text("~/.claude").foregroundStyle(.inkSubtle)
      } detail: {
        Text(
          """
          The login from `claude auth login`. Your hooks, CLAUDE.md, settings and plugins load \
          into Crampet's agents too.
          """)
      } accessory: {
        Text("Default").font(.caption).foregroundStyle(.inkSubtle)
      }
      HairlineDivider()
      DirectoryChoice(isSelected: directory != nil) {
        run { await model.setConfigDirectory(directory ?? model.isolatedConfigDirectory) }
      } title: {
        Text("Another directory")
      } detail: {
        VStack(alignment: .leading, spacing: Space.xxs) {
          Text((directory ?? model.isolatedConfigDirectory).abbreviatingWithTildeInPath)
            .font(.caption.monospaced())
            .foregroundStyle(directory == nil ? .inkSubtle : .ink)
          Text("Its own login, with none of your setup: agents behave the same on every Mac.")
        }
      } accessory: {
        Button("Choose…", action: choose)
          .buttonStyle(.crampet(.ghost))
          .controlSize(.small)
      }
    }
  }

  private func choose() {
    guard
      let directory = FolderPanel.choose(
        message: "Choose the folder Claude Code keeps the agents' login and settings in.",
        prompt: "Use This Folder",
        in: model.state?.configDirectory ?? model.isolatedConfigDirectory,
        showingHiddenFiles: true, creatingDirectories: true)
    else { return }
    run { await model.setConfigDirectory(directory) }
  }
}

private struct DirectoryChoice<Title: View, Detail: View, Accessory: View>: View {
  let isSelected: Bool
  let select: () -> Void
  @ViewBuilder let title: Title
  @ViewBuilder let detail: Detail
  @ViewBuilder let accessory: Accessory

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      Button(action: select) {
        HStack(alignment: .top, spacing: Space.md) {
          Image(systemName: isSelected ? "largecircle.fill.circle" : "circle")
            .foregroundStyle(isSelected ? .glacier : .inkSubtle)
          VStack(alignment: .leading, spacing: Space.xxs) {
            title.foregroundStyle(.ink)
            detail.font(.caption).foregroundStyle(.inkSubtle)
          }
          Spacer(minLength: 0)
        }
        .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .accessibilityAddTraits(isSelected ? .isSelected : [])
      accessory
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .background(isSelected ? Color.glacier.opacity(0.08) : .clear)
  }
}

/// Which `claude` agents run: the one on `PATH`, or a chosen one.
private struct ClaudeProgramSection: View {
  @Bindable var model: AgentSignInModel

  var body: some View {
    AgentsSection("Program") {
      HStack(spacing: Space.md) {
        Text(
          model.state?.claudePath?.path(percentEncoded: false) ?? "The claude found on PATH"
        )
        .font(.callout)
        .foregroundStyle(.inkMuted)
        .lineLimit(1)
        .truncationMode(.middle)
        Spacer(minLength: Space.md)
        Button("Choose…", action: choose)
          .buttonStyle(.crampet(.secondary))
        if model.state?.claudePath != nil {
          Button("Use PATH") { run { await model.setClaudePath(nil) } }
            .buttonStyle(.crampet(.ghost))
        }
      }
      .controlSize(.small)
      .padding(.horizontal, Space.lg)
      .padding(.vertical, Space.md)
    }
  }

  private func choose() {
    let panel = NSOpenPanel()
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.showsHiddenFiles = true
    panel.message = "Choose the claude executable, usually ~/.local/bin/claude."
    panel.prompt = "Choose"
    guard panel.runModal() == .OK, let path = panel.url else { return }
    run { await model.setClaudePath(path) }
  }
}

// MARK: - Variables

private struct VariablesTab: View {
  @Bindable var model: AgentSignInModel

  private static let presets:
    [(title: LocalizedStringKey, name: String, value: String, secret: Bool)] = [
      ("Anthropic API Key", "ANTHROPIC_API_KEY", "", true),
      ("Amazon Bedrock", "CLAUDE_CODE_USE_BEDROCK", "1", false),
      ("Google Vertex AI", "CLAUDE_CODE_USE_VERTEX", "1", false),
      ("Custom Base URL", "ANTHROPIC_BASE_URL", "https://", false),
    ]

  var body: some View {
    let variables = model.state?.variables ?? []
    if case .cloudProvider(let name) = model.state?.credential {
      HStack(spacing: Space.sm) {
        StatusDot(.pass)
        Text("Agents use \(name). It comes before the API key and the Claude account.")
          .font(.callout)
          .foregroundStyle(.inkMuted)
      }
    }
    AgentsSection("Variables", detail: "Passed to Claude Code for every agent turn") {
      if variables.isEmpty {
        Text(
          "None yet. Your login shell's ANTHROPIC_API_KEY, Bedrock and Vertex variables show up here."
        )
        .font(.callout)
        .foregroundStyle(.inkSubtle)
        .padding(.horizontal, Space.lg)
        .padding(.vertical, Space.md)
        .frame(maxWidth: .infinity, alignment: .leading)
      }
      ForEach(variables) { variable in
        VariableRow(variable: variable) {
          run { await model.removeVariable(named: variable.name) }
        } override: {
          model.prepareVariable(name: variable.name, isSecret: variable.isSecret)
        }
        HairlineDivider()
      }
      addForm
    }
    HStack(spacing: Space.sm) {
      Text("Presets").font(.caption).foregroundStyle(.inkSubtle)
      ForEach(Self.presets.indices, id: \.self) { index in
        let preset = Self.presets[index]
        Button(preset.title) {
          model.prepareVariable(name: preset.name, value: preset.value, isSecret: preset.secret)
        }
        .buttonStyle(.crampet(.secondary))
        .controlSize(.small)
      }
    }
    Text(
      """
      Your login shell's variables are read-only here: add the same name to override one. A \
      secret's value stays in the Keychain and never shows. From the CLI, a variable set for one \
      command wins over all of these.
      """
    )
    .font(.caption)
    .foregroundStyle(.inkSubtle)
  }

  private var addForm: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      HStack(spacing: Space.sm) {
        TextField("NAME", text: $model.variableName)
          .textFieldStyle(.crampet)
          .font(.code)
        Group {
          if model.variableIsSecret || model.variableMustBeSecret {
            SecureField("Value", text: $model.variableValue)
          } else {
            TextField("Value", text: $model.variableValue)
          }
        }
        .textFieldStyle(.crampet)
        .onSubmit { add() }
      }
      HStack(spacing: Space.sm) {
        Toggle("Secret: keep it in the Keychain", isOn: isSecret)
          .toggleStyle(.checkbox)
          .font(.callout)
          .disabled(model.variableMustBeSecret)
        Spacer(minLength: Space.md)
        Button("Add Variable", action: add)
          .buttonStyle(.crampet(.secondary))
          .disabled(!model.canAddVariable)
      }
      .controlSize(.small)
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .background(.canvas)
  }

  /// A credential's name is always a secret (Engine keeps it in the Keychain).
  private var isSecret: Binding<Bool> {
    Binding(
      get: { model.variableIsSecret || model.variableMustBeSecret },
      set: { model.variableIsSecret = $0 })
  }

  private func add() {
    guard model.canAddVariable else { return }
    run { await model.addVariable() }
  }
}

private struct VariableRow: View {
  let variable: AgentSignIn.Variable
  let remove: () -> Void
  let override: () -> Void

  var body: some View {
    HStack(spacing: Space.md) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        HStack(spacing: Space.sm) {
          Text(variable.name).font(.code).foregroundStyle(.ink)
          if variable.isSecret { StatusBadge("Secret", tone: .neutral) }
        }
        Text("\(variable.value ?? "••••••••") · \(variable.source.title)")
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
          .truncationMode(.middle)
      }
      Spacer(minLength: Space.md)
      switch variable.source {
      case .crampet:
        Button("Remove", action: remove).buttonStyle(.crampet(.ghost))
      case .loginShell:
        Button("Override", action: override).buttonStyle(.crampet(.ghost))
      case .process:
        EmptyView()
      }
    }
    .controlSize(.small)
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.sm + Space.xxs)
  }
}

// MARK: - Shared

private struct CredentialBadge: View {
  let credential: AgentSignIn.Credential?

  var body: some View {
    switch credential {
    case .cloudProvider(let name): StatusBadge(name, tone: .pass)
    case .apiKey(.keychain): StatusBadge("API key (Keychain)", tone: .pass)
    case .apiKey(.environment): StatusBadge("API key (environment)", tone: .pass)
    case .claudeLogin: StatusBadge("Claude account", tone: .pass)
    case .some(.missing): StatusBadge("Not signed in", tone: .attention)
    case nil: ProgressView().controlSize(.small)
    }
  }
}

private struct TestOutcomeText: View {
  let outcome: AgentSignInModel.TestOutcome?
  let credential: AgentSignIn.Credential?

  var body: some View {
    switch outcome {
    case .passed:
      Text("Claude answered.").font(.caption).foregroundStyle(.pass)
    case .failed(let error):
      Text(error.hint.map { "\(error.message). \($0)" } ?? error.message)
        .font(.caption)
        .foregroundStyle(.fail)
        .multilineTextAlignment(.trailing)
        .textSelection(.enabled)
        .frame(maxWidth: 320, alignment: .trailing)
    case nil:
      EmptyView()
    }
  }
}

extension AgentSignIn.Credential {
  /// Its place in the sign-in order (ADR-0017); `nil` when nothing is set up.
  fileprivate var rank: Int? {
    switch self {
    case .cloudProvider, .apiKey(.environment): 1
    case .apiKey(.keychain): 2
    case .claudeLogin: 3
    case .missing: nil
    }
  }
}

extension AgentSignIn {
  fileprivate var variablesSummary: String {
    let signing = cloudProvider ?? signingVariable
    let count = variables.count == 1 ? "1 variable" : "\(variables.count) variables"
    if let signing { return "\(signing) · \(count)" }
    return variables.isEmpty ? "None that sign in" : "\(count), none that sign in"
  }

  fileprivate var accountSummary: String {
    switch login {
    case .signedIn(let account):
      (account.details + ["in \(configDirectoryName)"]).joined(separator: " · ")
    case .signedOut: "Signed out of \(configDirectoryName)"
    case .unknown: "Needs Claude Code"
    }
  }
}

extension AgentSignIn.Variable.Source {
  fileprivate var title: String {
    switch self {
    case .loginShell: "login shell"
    case .crampet: "set here"
    case .process: "Crampet's environment"
    }
  }
}

// A button's action is synchronous, and the model's actions are async. The model owns the work,
// so nothing here needs to outlive the view or be cancelled with it.
private func run(_ action: @escaping @MainActor () async -> Void) {
  Task { await action() }
}
