import CrampetDevice
import CrampetPrimitives
import Foundation

extension DeviceTools {
  /// `mark_step`: the actions since the last boundary are the plan step's (docs/06-agents.md §2).
  /// Only with a recorder, which is all it's for.
  func markStepTool() throws -> AgentTool? {
    guard let recorder else { return nil }
    return try AgentTool(
      name: "mark_step",
      description: """
        Declares the plan step you were doing done, after its last action: `intent` is that \
        step's, as the plan words it. Call it once per step, before starting the next.
        """,
      inputSchema: """
        {"type":"object","properties":{"intent":{"type":"string","minLength":1}},\
        "required":["intent"],"additionalProperties":false}
        """,
      arguments: MarkStep.self
    ) { [scope] arguments in
      recorder.record(
        .stepBoundary(at: Date(), intent: scope.redaction.redacting(arguments.intent)))
      return .text("Marked the step done.")
    }
  }

  /// `ask_user`: ends the turn on a question, which the host shows the human; the answer is the
  /// next turn. Recorded as a note, so the trace reads the question before the reply.
  func askUserTool() throws -> AgentTool {
    try AgentTool(
      name: "ask_user",
      description: """
        Asks the user a question you can't answer from the plan or the screen: whether to go \
        ahead with a dangerous action, or which way to go when the app differs from the plan. \
        End your turn right after; the answer comes as the next message.
        """,
      inputSchema: """
        {"type":"object","properties":{"question":{"type":"string","minLength":1}},\
        "required":["question"],"additionalProperties":false}
        """,
      arguments: AskUser.self, endsTurn: true
    ) { [self] arguments in
      let question = scope.redaction.redacting(arguments.question)
      recorder?.record(.note(at: Date(), text: question))
      end(.asked(question: question))
      return .text("Asked. End your turn now.")
    }
  }

  /// `finish`, with the checks the agent proposes ending the flow with, each on an element of the
  /// latest screen (D68). A bad one is an error the agent can fix and call `finish` again with.
  func finishTool() throws -> AgentTool {
    try AgentTool(
      name: "finish",
      description: """
        Ends the task with a one-sentence summary of what you did and what the screen shows \
        now, or of what blocked you. When the task is done, add `assertions`: the checks that \
        prove it, each on an element of the most recent screen by ref, `visible` or `text` (the \
        element's text is exactly `text`), with `intent` saying in words what it checks. End \
        your turn right after.
        """,
      inputSchema: """
        {"type":"object","properties":{"summary":{"type":"string"},"assertions":{"type":"array",\
        "items":{"type":"object","properties":{"intent":{"type":"string","minLength":1},\
        "ref":\(Self.refProperty),"check":{"type":"string","enum":["visible","text"]},\
        "text":{"type":"string"}},"required":["intent","ref","check"],\
        "additionalProperties":false}}},"required":["summary"],"additionalProperties":false}
        """,
      arguments: Finish.self, endsTurn: true
    ) { [self] arguments in
      let redaction = scope.redaction
      let screen = await latest
      let assertions = try (arguments.assertions ?? []).map {
        try $0.proposed(on: screen, redacting: redaction)
      }
      let summary = redaction.redacting(arguments.summary)
      recorder?.record(.finish(.init(at: Date(), summary: summary, assertions: assertions)))
      end(.finished(summary: summary, assertions: assertions.map(\.intent)))
      return .text("Recorded. End your turn now.")
    }
  }
}

extension DeviceTools.Finish.Assertion {
  /// This assertion on `screen`, the latest one, already redacted; its words through `redaction`.
  ///
  /// - Throws: `INVALID_ARGS` when `ref` isn't an app element of `screen`, or a `text` check has
  ///   no `text`.
  fileprivate func proposed(on screen: Snapshot?, redacting redaction: SecretRedaction) throws
    -> InteractionTrace.ProposedAssertion
  {
    let ref = ElementRef(rawValue: ref)
    guard let screen, let target = InteractionTrace.Target(ref, on: screen) else {
      throw CrampetError(
        code: .invalidArguments, message: "\(ref) isn't on the latest screen",
        hint: "Assert on a ref from the most recent screen, or call observe and finish again")
    }
    guard !target.fingerprint.isSystem else {
      throw CrampetError(
        code: .invalidArguments, message: "\(ref) is on a system surface, which flows can't check",
        hint: "Assert on an element of the app")
    }
    let checked: InteractionTrace.ProposedAssertion.Check =
      switch (check, text) {
      case (.visible, _): .visible
      case (.text, let text?): .text(equals: redaction.redacting(text))
      case (.text, nil):
        throw CrampetError(
          code: .invalidArguments, message: "The `text` check of \(ref) has no `text`",
          hint: "Pass the text the element shows, exactly, or check `visible`")
      }
    return InteractionTrace.ProposedAssertion(redaction.redacting(intent), checked, on: target)
  }
}
