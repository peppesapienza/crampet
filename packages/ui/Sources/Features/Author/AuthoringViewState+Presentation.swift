import CrampetAgentFeed
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

// DesignSystem and AgentFeed never see the domain (ADR-0014): authoring states map to their tones
// and identities here.

extension AuthoringViewState {
  var statusTitle: LocalizedStringKey {
    switch phase {
    case nil, .planning: "Planning"
    case .awaitingPlanReview: "Review the plan"
    case .preparing: "Preparing"
    case .exploring: "Exploring"
    case .needsInput: question?.confirms.isEmpty == false ? "Needs your OK" : "Needs an answer"
    case .awaitingReview: "Review the walk"
    case .synthesizing: "Writing"
    case .verifying: "Verifying"
    case .awaitingSave: "Ready to save"
    case .done: "Saved"
    case .failed: "Failed"
    case .cancelled: "Cancelled"
    }
  }

  var statusTone: StatusTone {
    switch phase {
    case nil, .planning, .preparing, .exploring, .synthesizing, .verifying: .running
    case .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave: .attention
    case .done: .pass
    case .failed: .fail
    case .cancelled: .neutral
    }
  }

  /// `authored.sign-in · staging`.
  var setupLine: String {
    let parts = [flowID?.rawValue, environment]
    let line = parts.compactMap(\.self).joined(separator: " · ")
    return line.isEmpty ? "Waiting for the log" : line
  }

  /// `sonnet-5-5 · $0.02`: the model at work and what the session spent.
  var contextLine: String? {
    let parts = [currentModel?.shortModel, costUSD > 0 ? costUSD.dollars : nil].compactMap(\.self)
    return parts.isEmpty ? nil : parts.joined(separator: " · ")
  }

  /// Where the plan is before it's approved, in the checklist's place: `Drafting…`.
  var planStatus: Text? {
    guard !isPlanApproved, !isOver else { return nil }
    switch phase {
    case nil, .planning:
      return plan == nil ? Text("Drafting…") : Text("Revising…")
    case .awaitingPlanReview:
      guard let plan else { return nil }
      return Text("^[\(plan.intents.count) step](inflect: true) · waiting for your review")
    default:
      return nil
    }
  }

  /// The approved plan's steps, then the stages after the walk, as the checklist ticks them off.
  var checklist: [[ChecklistItem]] {
    guard let plan, isPlanApproved else { return [] }
    let rank = Self.rank(phase == .done ? .awaitingSave : reachedPhase)
    let walked = rank > Self.rank(.needsInput)
    let walking = phase == .exploring || phase == .needsInput
    let steps = plan.intents.enumerated().map { index, intent in
      let state: ChecklistItem.State =
        if walked || index < markedSteps.count {
          .done
        } else if walking && index == markedSteps.count {
          .current
        } else {
          .pending
        }
      return ChecklistItem(intent, state: state)
    }
    let stages: [(String, Phase)] = [
      ("Review", .awaitingReview), ("Write", .synthesizing), ("Verify", .verifying),
      ("Save", .awaitingSave),
    ]
    let after = stages.map { title, stage in
      let state: ChecklistItem.State =
        if phase == .done || rank > Self.rank(stage) {
          .done
        } else if rank == Self.rank(stage) && !isOver {
          .current
        } else {
          .pending
        }
      return ChecklistItem(title, state: state)
    }
    return [steps, after]
  }

  /// Where the walk is: `Step 2 of 3`.
  var walkProgress: String? {
    guard let plan, !plan.intents.isEmpty else { return nil }
    return "Step \(min(markedSteps.count + 1, plan.intents.count)) of \(plan.intents.count)"
  }

  /// What's under way while nothing waits for the person, and where the feed draws it.
  var live: LiveWork? {
    guard let phase, !isOver, !awaitsReply else {
      return phase == nil ? LiveWork(agent: .init(role: "planner"), title: "Drafting a plan") : nil
    }
    let last = feed.last?.kind
    switch phase {
    case .planning:
      return LiveWork(
        agent: .init(role: "planner"), title: plan == nil ? "Drafting a plan" : "Revising the plan")
    case .exploring:
      if case .turn(let turn) = last, turn.role == "operator" {
        return LiveWork(agent: .init(role: "operator"), title: "Working", inTurn: true)
      }
      return LiveWork(agent: .init(role: "operator"), title: "Starting on the device")
    case .preparing, .synthesizing, .verifying:
      if case .work = last {
        return LiveWork(agent: .crampet, title: phase.workTitle, inTurn: true)
      }
      return LiveWork(agent: .crampet, title: phase.workTitle)
    default:
      return nil
    }
  }

  private static func rank(_ phase: Phase) -> Int {
    let order: [Phase] = [
      .planning, .awaitingPlanReview, .preparing, .exploring, .needsInput, .awaitingReview,
      .synthesizing, .verifying, .awaitingSave,
    ]
    return order.firstIndex(of: phase) ?? 0
  }
}

extension AuthoringViewState.Phase {
  /// The divider that opens the phase's stretch of the feed.
  var markerTitle: LocalizedStringKey {
    switch self {
    case .preparing: "Prepare"
    case .exploring: "Explore"
    case .synthesizing: "Write"
    case .verifying: "Verify"
    default: ""
    }
  }

  /// What's under way, in the present tense.
  var workTitle: LocalizedStringKey {
    switch self {
    case .planning: "Drafting a plan"
    case .preparing: "Building the app and preparing the simulator"
    case .exploring: "Walking the plan on the device"
    case .synthesizing: "Writing the flow from the walk"
    case .verifying: "Verifying the draft from a clean launch"
    default: ""
    }
  }
}

extension AgentIdentity {
  /// Crampet's own steps between the agents' turns.
  static let crampet = AgentIdentity("Crampet", tint: .inkMuted)

  /// The role's name and tint, as the feed and the inspector name it.
  init(role: String) {
    switch role {
    case "planner": self.init("Planner", tint: .iris)
    case "operator": self.init("Operator", tint: .glacier)
    case "synthesiser", "synthesizer": self.init("Synthesiser", tint: .ember)
    default: self.init(role.roleTitle, tint: .inkMuted)
    }
  }
}

extension AuthoringViewState.Action {
  /// `Tapped #home.continue`; `Couldn't tap #home.continue` when it was refused.
  var title: Text {
    let verb = outcome == .failed ? "Couldn't \(tool.toolVerb)" : tool.toolPastTense
    guard let target else { return Text(verb) }
    return Text("\(verb) \(Text(target).font(.code))")
  }

  /// What it typed, or why it didn't change the screen.
  var note: Text? {
    switch outcome {
    case .changed: detail.map { Text("“\($0)”") }
    case .unchanged: Text("no change")
    case .timedOut: Text("timed out")
    case .failed: Text(message?.refusalCode ?? "refused")
    }
  }

  var status: TraceStatus {
    switch outcome {
    case .changed, .unchanged: .done
    case .timedOut: .warning
    case .failed: .failed
    }
  }

  var systemImage: String {
    switch tool {
    case "tap", "long_press": "hand.tap"
    case "fill": "character.cursor.ibeam"
    case "fill_secret": "key"
    case "swipe", "scroll": "hand.draw"
    case "back": "chevron.backward"
    case "handle_alert": "exclamationmark.bubble"
    case "hide_keyboard": "keyboard.chevron.compact.down"
    case "relaunch": "arrow.clockwise"
    case "wait_for": "hourglass"
    case "observe": "eye"
    case "screenshot": "camera"
    default: "wrench.adjustable"
    }
  }
}

extension String {
  /// The tool as a verb after "Couldn't": `long_press` as `long-press`.
  fileprivate var toolVerb: String {
    switch self {
    case "long_press": "long-press"
    case "fill_secret": "fill a secret in"
    case "handle_alert": "answer the alert"
    case "hide_keyboard": "hide the keyboard"
    case "wait_for": "wait for"
    case "observe": "read the screen"
    case "screenshot": "take a screenshot"
    default: replacingOccurrences(of: "_", with: " ")
    }
  }

  fileprivate var toolPastTense: String {
    switch self {
    case "tap": "Tapped"
    case "long_press": "Long-pressed"
    case "fill": "Filled"
    case "fill_secret": "Filled a secret in"
    case "swipe": "Swiped"
    case "scroll": "Scrolled"
    case "back": "Went back"
    case "handle_alert": "Answered the alert"
    case "hide_keyboard": "Hid the keyboard"
    case "relaunch": "Relaunched the app"
    case "wait_for": "Waited for"
    case "observe": "Read the screen"
    case "screenshot": "Took a screenshot"
    default: replacingOccurrences(of: "_", with: " ").roleTitle
    }
  }

  /// `confirmation required` from `CONFIRMATION_REQUIRED: …`: a refusal's code, when it leads.
  fileprivate var refusalCode: String? {
    guard let colon = firstIndex(of: ":") else { return nil }
    let head = self[..<colon]
    guard !head.isEmpty, head.allSatisfy({ $0.isUppercase || $0 == "_" }) else { return nil }
    return head.replacingOccurrences(of: "_", with: " ").lowercased()
  }

  /// A log line's lead, before its first `: `, and whether there's more after it.
  var lead: (title: String, isCut: Bool) {
    let firstLine = split(whereSeparator: \.isNewline).first.map(String.init) ?? self
    if let range = firstLine.range(of: ": ") {
      return (String(firstLine[..<range.lowerBound]), true)
    }
    return (firstLine, firstLine != self)
  }

  /// The first line, cut to 60 characters, for quoting in a one-line note.
  var excerpt: String {
    let line = trimmed.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
    if line.count > 60 { return String(line.prefix(59)) + "…" }
    return line == trimmed ? line : line + "…"
  }

  /// `sonnet-5-5` from `claude-sonnet-5-5`: every agent is Claude, so the family says it.
  var shortModel: String {
    hasPrefix("claude-") ? String(dropFirst("claude-".count)) : self
  }

  /// `operator` as `Operator`, for a role's name in a sentence.
  var roleTitle: String { prefix(1).uppercased() + dropFirst() }
}

extension AuthoringViewState.Verification {
  var verdict: String {
    let duration = Duration.milliseconds(durationMs).brief
    return switch status {
    case .passed: "Passed from a clean launch in \(duration)"
    case .failed, .error:
      """
      Failed\(stoppedAt.map { " at \($0)" } ?? ""): \(error?.message ?? status.rawValue)
      """
    }
  }
}

extension Double {
  /// `$0.02`: what an agent spent, as `crampet author` prints it.
  var dollars: String { String(format: "$%.2f", self) }
}
