import ArgumentParser
import CrampetEngine
import CrampetFlows
import CrampetPrimitives
import Foundation

/// What `crampet author` prints as an authoring session goes, and what it knows for its prompts:
/// the plan, the question, the recording and the draft, all from the session's events, so it
/// says only what the log says.
struct AuthoringReport: Sendable {
  private(set) var state: SessionEvent.AuthoringState?
  private(set) var error: CrampetError?
  private(set) var plan: SessionEvent.PlanRecord?
  private(set) var question: (text: String, confirms: [String])?
  private(set) var steps: [String] = []
  private(set) var draft: SessionEvent.FlowText?
  /// The draft the Synthesiser pass reviewed, which its version is shown against.
  private var deterministic: SessionEvent.FlowText?
  private(set) var verification: SessionEvent.FlowRecord?
  private(set) var saved: (flowID: FlowID, path: String)?
  private(set) var costUSD = 0.0

  /// Whether the session waits for a reply after `entry`: it reached a state that waits, or the
  /// human's plan edit kept it in review.
  private(set) var awaitsReply = false

  /// Takes in the session's next entry and returns the lines that show it.
  mutating func record(_ entry: SessionEntry) -> [String] {
    awaitsReply = false
    switch entry.event {
    case .authoringStateChanged(let state, let error):
      self.state = state
      self.error = error
      awaitsReply = state.awaitsReply
      return lines(entering: state)
    case .planProposed(let plan), .planEdited(let plan):
      self.plan = plan
      awaitsReply = state == .awaitingPlanReview
      return plan.lines
    case .agentStarted(let role, let model):
      return ["The \(role) runs on \(model)."]
    case .agentSaid(_, let text):
      return text.split(whereSeparator: \.isNewline).map { "  › \($0)" }
    case .agentSpent(_, _, let cost):
      costUSD += cost
      return []
    case .traceAction(let action):
      return [action.line]
    case .traceStepMarked(let intent):
      steps.append(intent)
      return ["  ✓ \(intent)"]
    case .questionAsked(let text, let confirms):
      question = (text, confirms)
      return ["", "The Operator asks: \(text)"]
    case .questionAnswered:
      question = nil
      return []
    case .explorationFinished(let summary, let assertions):
      var lines = ["", "Recording: \(summary)"]
      if !steps.isEmpty {
        lines.append("  Steps marked:")
        lines += steps.map { "    - \($0)" }
      }
      if !assertions.isEmpty {
        lines.append("  Proposed checks:")
        lines += assertions.map { "    - \($0)" }
      }
      return lines
    case .recordingRejected:
      steps = []
      return []
    case .draftReviewed(let deterministic):
      self.deterministic = deterministic
      return []
    case .draftSynthesized(let attempt, let flow):
      draft = flow
      guard attempt == 1 else {
        return ["Draft \(attempt), after the last one failed its verification."]
      }
      return deterministic.map { flow.review(of: $0) } ?? []
    case .draftVerified(_, let run, let runs, let result):
      verification = result
      var lines = [result.verdict(run: run, of: runs)]
      if result.status == .passed, run == runs {
        lines.append("Golden: the draft passed \(runs) \(runs == 1 ? "run" : "runs in a row").")
      }
      return lines
    case .flowSaved(let flowID, let path):
      saved = (flowID, path)
      return ["Saved \(flowID) to .crampet/flows/\(path)"]
    case .log(let level, let message):
      return SessionEvent.printed(level, message)
    case .authoringStarted, .planRevisionRequested, .traceFinished, .recordingApproved,
      .planApproved, .artifactCreated, .stateChanged, .runSelected, .runStarted, .runFlowStarted,
      .runStepStarted,
      .runStepResult, .runFlowFinished:
      return []
    }
  }

  private func lines(entering state: SessionEvent.AuthoringState) -> [String] {
    switch state {
    case .planning: ["Planning…"]
    case .preparing: ["Building the app and preparing the simulator…"]
    case .exploring: ["Exploring…"]
    case .synthesizing: ["Writing the flow…"]
    case .verifying: ["Verifying the draft, each run from a clean launch…"]
    case .awaitingSave:
      ["", "The flow:", ""] + (draft?.indented ?? [])
    case .cancelled: ["Cancelled; nothing was saved."]
    case .awaitingPlanReview, .needsInput, .awaitingReview, .done, .failed: []
    }
  }

  /// 0 once the flow is saved; 1 when the session failed or ended unsaved; 130 when cancelled by
  /// Ctrl-C, which the command decides.
  var exitCode: ExitCode {
    state == .done ? .success : ExitCode(1)
  }

  /// How it ended, for the last line.
  var summary: String {
    let cost = costUSD > 0 ? String(format: " The Operator spent $%.2f.", costUSD) : ""
    return switch state {
    case .done: "Done.\(cost)"
    case .failed: "The session failed.\(cost)"
    case .cancelled: "Not saved.\(cost)"
    default: "The session ended early.\(cost)"
    }
  }
}

extension SessionEvent.FlowText {
  /// What the Synthesiser pass changed in `deterministic` to make this, as a unified diff.
  fileprivate func review(of deterministic: Self) -> [String] {
    let diff = FlowDiff(base: deterministic.text, patched: text)
    guard !diff.isEmpty else { return ["The Synthesiser pass kept the draft as it was."] }
    let lines = diff.unified(path: "\(id).flow.yaml").split(separator: "\n")
    return ["", "The Synthesiser pass changed the draft:"] + lines.map { "  \($0)" }
  }

  /// The flow's lines, indented, as the human reviews it before saving.
  fileprivate var indented: [String] {
    text.split(separator: "\n", omittingEmptySubsequences: false).map { "  \($0)" }
  }
}

extension SessionEvent.PlanRecord {
  /// The plan as the human reviews it.
  fileprivate var lines: [String] {
    var lines = ["", "Plan:"]
    if !reusedFlows.isEmpty {
      lines.append("  First runs: \(reusedFlows.map(\.rawValue).joined(separator: ", "))")
    }
    lines += intents.enumerated().map { "  \($0.offset + 1). \($0.element)" }
    if !vars.isEmpty { lines.append("  Variables: \(vars.joined(separator: ", "))") }
    if !secrets.isEmpty { lines.append("  Secrets: \(secrets.joined(separator: ", "))") }
    for question in questions {
      lines.append("  Question: \(question.text) — \(question.answer ?? "(unanswered)")")
    }
    return lines
  }

  var unanswered: [Question] { questions.filter { $0.answer == nil } }
}

extension SessionEvent.TraceAction {
  /// `  tap #home.next`, `  fill #signIn.email “qa@example.com”`, with a refusal's first line.
  fileprivate var line: String {
    let words = [tool, target, detail].compactMap(\.self).joined(separator: " ")
    return switch outcome {
    case .changed: "    \(words)"
    case .unchanged: "    \(words) (nothing changed)"
    case .timedOut: "    \(words) (timed out)"
    case .failed:
      "    \(words) — refused: \(message?.split(whereSeparator: \.isNewline).first ?? "")"
    }
  }
}

extension SessionEvent.FlowRecord {
  /// `Run 2 of 3 passed (1.2 s).`, or where and why it failed.
  fileprivate func verdict(run: Int, of runs: Int) -> String {
    let duration = Duration.milliseconds(durationMs).shown
    return switch status {
    case .passed: "  Run \(run) of \(runs) passed (\(duration))."
    case .failed, .error:
      """
        Run \(run) of \(runs) failed\(stoppedAt.map { " at \($0)" } ?? ""): \
      \(error?.message ?? status.rawValue)
      """
    }
  }
}

/// Asks the human what an authoring session waits for, one line at a time, and sends the reply.
/// A reply the session refuses is reported and asked again.
struct AuthoringPrompter {
  /// The next line typed after showing a prompt; `nil` at the end of input or once cancelled.
  let line: (String) async -> String?
  let reply: (AuthoringReply) async throws -> Void
  let say: (String) -> Void

  enum Outcome: Equatable {
    case replied
    /// `q`, a `no` to saving, or the end of input: the session should be cancelled.
    case quit
  }

  func ask(_ report: AuthoringReport) async -> Outcome {
    while true {
      do {
        guard let reply = try await next(report) else { return .quit }
        try await self.reply(reply)
        return .replied
      } catch let error as CrampetError {
        say("error: \(error.message)\(error.hint.map { "\nhint: \($0)" } ?? "")")
      } catch {
        say("error: \(error.localizedDescription)")
      }
    }
  }

  /// The reply to send, or `nil` to quit.
  private func next(_ report: AuthoringReport) async throws -> AuthoringReply? {
    switch report.state {
    case .awaitingPlanReview:
      guard let plan = report.plan else { return nil }
      if !plan.unanswered.isEmpty {
        var answers: [String: String] = [:]
        for question in plan.unanswered {
          guard let answer = try await text("\(question.text) ") else { return nil }
          answers[question.text] = answer
        }
        return .editPlan(plan.answering(answers))
      }
      guard
        let answer = try await text(
          "Approve the plan? y approves, or type what to change (q quits): ")
      else { return nil }
      return answer.isYes ? .approvePlan : .revisePlan(feedback: answer)

    case .needsInput:
      guard let question = report.question else { return nil }
      if !question.confirms.isEmpty {
        let labels = question.confirms.map { "“\($0)”" }.joined(separator: ", ")
        guard
          let answer = try await text(
            "\(labels) is dangerous: y allows it once, or type your answer (q quits): ")
        else { return nil }
        return answer.isYes ? .allowOnce : .answer(answer)
      }
      guard let answer = try await text("Your answer (q quits): ") else { return nil }
      return .answer(answer)

    case .awaitingReview:
      guard
        let answer = try await text(
          "Approve the recording? y approves, or type what to do differently (q quits): ")
      else { return nil }
      return answer.isYes ? .approveRecording : .rejectRecording(feedback: answer)

    case .awaitingSave:
      guard let answer = try await text("Save it? y saves, n quits without saving: ") else {
        return nil
      }
      if answer.isYes { return .save }
      if answer.isNo { return nil }
      throw CrampetError(code: .invalidArguments, message: "Type y or n")

    default:
      return nil
    }
  }

  /// A line that isn't empty, asking again for an empty one; `nil` for `q` or the end of input.
  private func text(_ prompt: String) async throws -> String? {
    while true {
      guard let line = await line(prompt) else { return nil }
      let text = line.trimmingCharacters(in: .whitespacesAndNewlines)
      if text == "q" || text == "quit" { return nil }
      if !text.isEmpty { return text }
    }
  }
}

extension String {
  fileprivate var isYes: Bool { ["y", "yes"].contains(lowercased()) }
  fileprivate var isNo: Bool { ["n", "no"].contains(lowercased()) }
}
