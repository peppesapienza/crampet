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
    ScrollView {
      VStack(alignment: .leading, spacing: Space.xl) {
        VStack(alignment: .leading, spacing: Space.xxs) {
          Text("Agents").font(.title2.weight(.semibold))
          Text("The coding agents that author and heal flows. Runs never use one.")
            .font(.callout)
            .foregroundStyle(.inkSubtle)
        }
        AgentsSection("Agent programs") {
          NavigationLink(value: AgentPage.claudeCode) {
            ProgramRow(state: model.agents.state)
          }
          .buttonStyle(TableRowButtonStyle())
          HairlineDivider()
          LaterProgramsRow()
        }
        if let project = model.project {
          AgentsSection(
            "By role", detail: "Saved to crampet.yaml, shared with your team and CI"
          ) {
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
      .padding(Space.xl)
      .frame(maxWidth: 760, alignment: .leading)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .navigationDestination(for: AgentPage.self) { _ in
      ClaudeCodeView(model: model.agents)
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

/// A page the Agents screen pushes: one per agent program (Codex joins with #198).
enum AgentPage: Hashable {
  case claudeCode
}

/// A titled table of rows on a surface, as the prototype's panels.
struct AgentsSection<Content: View>: View {
  private let title: LocalizedStringKey
  private let detail: LocalizedStringKey?
  private let content: Content

  init(
    _ title: LocalizedStringKey, detail: LocalizedStringKey? = nil,
    @ViewBuilder content: () -> Content
  ) {
    self.title = title
    self.detail = detail
    self.content = content()
  }

  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: Space.md) {
        Text(title).font(.headline)
        Spacer(minLength: Space.md)
        if let detail {
          Text(detail).font(.caption).foregroundStyle(.inkSubtle)
        }
      }
      .padding(.horizontal, Space.lg)
      .padding(.vertical, Space.md)
      HairlineDivider()
      content
    }
    .tableSurface()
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
      guard case .signedIn(_, let account) = state.login else { return "Claude account" }
      return ([account.email, account.plan].compactMap { $0 } + [state.configDirectoryName])
        .joined(separator: " · ")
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
      .frame(width: Space.xl + Space.xs, height: Space.xl + Space.xs)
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
            .font(.callout.monospaced())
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
    .onAppear { pinnedID = isAlias ? "" : agent.model ?? "" }
    .onChange(of: agent.model) { pinnedID = isAlias ? "" : agent.model ?? "" }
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
