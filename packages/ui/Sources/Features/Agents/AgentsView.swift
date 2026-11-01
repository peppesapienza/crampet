import CrampetDesignSystem
import CrampetEngine
import CrampetProjects
import CrampetWorkspace
import SwiftUI

/// The Agents screen (#197): the coding agents this Mac can run, then which agent and model each
/// of the project's roles uses. Signing in is this Mac's; the roles are the project's
/// `crampet.yaml`, shared with the team and CI.
struct AgentsView: View {
  let model: ProjectWindowModel

  var body: some View {
    // In place rather than pushed, as a flow's page: the breadcrumbs lead back (D56).
    if model.agentPage == .claudeCode {
      ClaudeCodeView(model: model.agents)
        .onExitCommand { model.agentPage = nil }
    } else {
      list
    }
  }

  private var list: some View {
    Page {
      PageHeader(
        Text("Agents"),
        subtitle: Text("The coding agents that author and heal flows. Runs never use one."))
    } content: {
      Panel(Text("Agent programs")) {
        Button {
          model.agentPage = .claudeCode
        } label: {
          ProgramRow(state: model.agents.state)
        }
        .buttonStyle(TableRowButtonStyle())
        HairlineDivider()
        LaterProgramsRow()
      }
      if let project = model.project {
        Panel(Text("By role")) {
          Text("Saved to crampet.yaml, shared with your team and CI")
        } content: {
          RoleHeaderRow()
          ForEach(ProjectConfig.AgentRole.allCases, id: \.self) { role in
            HairlineDivider()
            RoleRow(role: role, agent: project.config.agents[role]) { model in
              // A picker's action is synchronous, and saving reads and writes a file.
              Task {
                await self.model.setAgent(
                  role, program: project.config.agents[role].program, model: model)
              }
            }
          }
        }
        Text(
          """
          "Latest" follows new releases of the family (D12); each session's log records the \
          exact model. Saving rewrites crampet.yaml in canonical form, without its comments.
          """
        )
        .font(.caption)
        .foregroundStyle(.inkSubtle)
      }
    }
    .task { await model.agents.refresh() }
    .alert(
      "Can't Change the Role", isPresented: isShowingFailure, presenting: model.agentRoleFailure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure.hint.map { "\(failure.message)\n\n\($0)" } ?? failure.message)
    }
  }

  private var isShowingFailure: Binding<Bool> {
    Binding(
      get: { model.agentRoleFailure != nil }, set: { if !$0 { model.agentRoleFailure = nil } })
  }
}

/// Claude Code's row: whether it's ready and as whom.
private struct ProgramRow: View {
  let state: AgentSignIn?

  var body: some View {
    HStack(spacing: Space.md) {
      ProgramTile("C")
      VStack(alignment: .leading, spacing: Space.xxs) {
        HStack(spacing: Space.sm) {
          Text("Claude Code").foregroundStyle(.ink)
          if let state {
            StatusBadge(
              state.credential == .missing ? "Not signed in" : "Ready",
              tone: state.credential == .missing ? .attention : .pass)
          }
        }
        Text(detail).font(.caption).foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      StatusBadge("Default", tone: .agent)
      Image(systemName: "chevron.right").foregroundStyle(.inkSubtle)
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .contentShape(.rect)
  }

  private var detail: String {
    guard let state else { return "Checking…" }
    switch state.credential {
    case .claudeLogin:
      guard case .signedIn(let account) = state.login else { return "Claude account" }
      return (account.details + [state.configDirectoryName]).joined(separator: " · ")
    case .apiKey(.environment): return "ANTHROPIC_API_KEY from the environment"
    case .apiKey(.keychain): return "API key in the Keychain"
    case .cloudProvider(let name): return name
    case .missing: return "Installed. Sign in to use it."
    }
  }
}

private struct LaterProgramsRow: View {
  var body: some View {
    HStack(spacing: Space.md) {
      ProgramTile("+")
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("More agents").foregroundStyle(.inkMuted)
        Text("Codex and others, once Crampet can run them")
          .font(.caption)
          .foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      Text("Later").font(.caption).foregroundStyle(.inkSubtle)
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .opacity(0.7)
  }
}

private struct ProgramTile: View {
  private let initial: String

  init(_ initial: String) {
    self.initial = initial
  }

  var body: some View {
    let tile = RoundedRectangle(cornerRadius: Radius.group, style: .continuous)
    Text(initial)
      .font(.headline)
      .foregroundStyle(.ink)
      .frame(width: 28, height: 28)
      .background(.raised, in: tile)
      .overlay { tile.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline) }
  }
}

private enum RoleColumns {
  static let agent: CGFloat = 140
  static let model: CGFloat = 200
}

private struct RoleHeaderRow: View {
  var body: some View {
    HStack(spacing: Space.md) {
      Text("Role").frame(maxWidth: .infinity, alignment: .leading)
      Text("Agent").frame(width: RoleColumns.agent, alignment: .leading)
      Text("Model").frame(width: RoleColumns.model, alignment: .leading)
    }
    .font(.caption)
    .foregroundStyle(.inkSubtle)
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.sm)
  }
}

/// A role, its agent (only Claude Code until #198) and its model: an alias of the latest of a
/// family, or a pinned id (D12).
private struct RoleRow: View {
  let role: ProjectConfig.AgentRole
  let agent: ProjectConfig.Agent
  let setModel: (String?) -> Void

  @State private var isPinning = false
  @State private var pinnedID = ""

  private static let aliases: [(alias: String, title: LocalizedStringKey)] = [
    ("sonnet", "Sonnet · latest"), ("opus", "Opus · latest"), ("haiku", "Haiku · latest"),
  ]

  private enum Choice: Hashable {
    case standard
    case alias(String)
    case pinned
  }

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text(role.title).foregroundStyle(.ink)
        Text(role.purpose).font(.caption).foregroundStyle(.inkSubtle)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      Picker("Agent", selection: .constant(ProjectConfig.AgentProgram.claude)) {
        Text("Claude Code").tag(ProjectConfig.AgentProgram.claude)
      }
      .labelsHidden()
      .disabled(true)
      .help("Codex joins with #198")
      .frame(width: RoleColumns.agent, alignment: .leading)
      VStack(alignment: .leading, spacing: Space.xs) {
        Picker("Model", selection: choice) {
          Text("Default · Sonnet").tag(Choice.standard)
          ForEach(Self.aliases, id: \.alias) { option in
            Text(option.title).tag(Choice.alias(option.alias))
          }
          Divider()
          Text("Pin a Model ID…").tag(Choice.pinned)
        }
        .labelsHidden()
        if isPinned {
          TextField("claude-opus-5-5", text: $pinnedID)
            .textFieldStyle(.crampet)
            .font(.code)
            .onSubmit {
              let id = pinnedID.trimmingCharacters(in: .whitespaces)
              if !id.isEmpty { setModel(id) }
            }
            .help("Press Return to save")
        }
      }
      .frame(width: RoleColumns.model, alignment: .leading)
    }
    .padding(.horizontal, Space.lg)
    .padding(.vertical, Space.md)
    .onChange(of: agent.model, initial: true) { pinnedID = isAlias ? "" : agent.model ?? "" }
  }

  private var isAlias: Bool {
    Self.aliases.contains { $0.alias == agent.model }
  }

  private var isPinned: Bool {
    isPinning || (agent.model != nil && !isAlias)
  }

  private var choice: Binding<Choice> {
    Binding {
      if isPinned { return .pinned }
      return agent.model.map(Choice.alias) ?? .standard
    } set: { choice in
      switch choice {
      case .standard:
        isPinning = false
        setModel(nil)
      case .alias(let alias):
        isPinning = false
        setModel(alias)
      case .pinned:
        isPinning = true
      }
    }
  }
}

extension ProjectConfig.AgentRole {
  fileprivate var title: LocalizedStringKey {
    switch self {
    case .planner: "Planner"
    case .operator: "Operator"
    case .synthesizer: "Synthesizer"
    case .triage: "Triage"
    case .healer: "Healer"
    }
  }

  fileprivate var purpose: LocalizedStringKey {
    switch self {
    case .planner: "Turns a journey into a plan"
    case .operator: "Drives the app on the simulator"
    case .synthesizer: "Reviews the flow made from a recording"
    case .triage: "Explains why a run failed"
    case .healer: "Proposes a verified fix"
    }
  }
}

/// The Agents screen's inspector, as the prototype's: who runs the roles, the `agents:` section a
/// change saves, and what differs between agents.
struct AgentsInspectorSections: View {
  let agents: ProjectConfig.Agents
  let signIn: AgentSignIn?

  var body: some View {
    InspectorSection("Agents") {
      LabeledContent("Default", value: agents.defaultProgram.title)
      LabeledContent("Roles changed") { Text("\(changedRoles)").monospacedDigit() }
      LabeledContent("Ready") {
        Text("\(readyCount) of \(ProjectConfig.AgentProgram.allCases.count)").monospacedDigit()
      }
    }
    InspectorSection("crampet.yaml") {
      let shape = RoundedRectangle(cornerRadius: Radius.group, style: .continuous)
      Text(yaml)
        .font(.caption.monospaced())
        .foregroundStyle(.inkMuted)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.md)
        .padding(.vertical, Space.sm)
        .background(.canvas, in: shape)
        .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    } footer: {
      Text("Only what differs from the defaults is written. Commit it like any other change.")
    }
    InspectorSection("How They Differ") {
      Group {
        Text(
          """
          Every agent drives the device through the same Crampet tools and gets the same \
          prompts. Only the program, its sign-in and its variables differ.
          """
        )
        Text(
          "A role whose agent isn't signed in can't start: its sessions say which agent to set up."
        )
      }
      .foregroundStyle(.inkSubtle)
    }
  }

  private var changedRoles: Int {
    ProjectConfig.AgentRole.allCases.count { agents[$0] != $0.defaultAgent }
  }

  /// Claude Code is the only agent until #198.
  private var readyCount: Int {
    guard let signIn, signIn.credential != .missing else { return 0 }
    return 1
  }

  private var yaml: String {
    let section = agents.yaml.trimmingCharacters(in: .newlines)
    return section.isEmpty
      ? "# no agents: section\n# every role uses Claude Code\n# on sonnet (latest)" : section
  }
}

/// The Claude Code page's inspector, as the prototype's: what agents would sign in with now, and
/// which roles run on it.
struct ClaudeCodeInspectorSections: View {
  let agents: ProjectConfig.Agents
  let signIn: AgentSignIn?

  var body: some View {
    InspectorSection("In Use") {
      if let signIn {
        LabeledContent("Method", value: method(signIn.credential))
        if signIn.credential == .claudeLogin, case .signedIn(let account) = signIn.login {
          if let email = account.email {
            LabeledContent("Account") { Text(email).lineLimit(1).truncationMode(.middle) }
          }
          if let plan = account.plan { LabeledContent("Plan", value: plan) }
        }
        LabeledContent("Directory") { Text(signIn.configDirectoryName).font(.code) }
      } else {
        Text("Checking…").foregroundStyle(.inkSubtle)
      }
      LabeledContent("Runs roles", value: roles)
    }
  }

  private func method(_ credential: AgentSignIn.Credential) -> String {
    switch credential {
    case .claudeLogin: "Claude account"
    case .apiKey(.environment): "API key (environment)"
    case .apiKey(.keychain): "API key (Keychain)"
    case .cloudProvider(let name): name
    case .missing: "Not signed in"
    }
  }

  private var roles: String {
    let all = ProjectConfig.AgentRole.allCases
    let count = all.count { agents.program(for: $0) == .claude }
    return count == all.count ? "all" : count == 0 ? "none" : "\(count) of \(all.count)"
  }
}

extension ProjectConfig.AgentProgram {
  fileprivate var title: String {
    switch self {
    case .claude: "Claude Code"
    }
  }
}
