import CrampetDevice
import CrampetPrimitives
import Foundation

/// What `relaunch` needs from the host: the app's launch is the engine's (it knows the build, the
/// device and the launch arguments), not the tool layer's.
public protocol AppRelauncher: Sendable {
  /// Terminates the app and launches it again; with `clearState`, reinstalled first so it starts
  /// with no data.
  func relaunch(clearState: Bool) async throws
}

extension DeviceTools {
  struct LongPress: Decodable, Sendable {
    let ref: String
    let durationMs: Int?

    enum CodingKeys: String, CodingKey {
      case ref
      case durationMs = "duration_ms"
    }
  }

  struct Gesture: Decodable, Sendable {
    let direction: DeviceSession.ScrollDirection
    let ref: String?

    var element: ElementRef? { ref.map(ElementRef.init(rawValue:)) }
  }

  struct Alert: Decodable, Sendable {
    enum Action: String, Decodable, Sendable {
      case accept, dismiss
      case tapButton = "tap_button"
    }
    let action: Action
    let label: String?

    /// - Throws: `INVALID_ARGS` for `tap_button` without a `label`.
    func deviceAction() throws -> DeviceAlert.Action {
      switch action {
      case .accept: return .accept
      case .dismiss: return .dismiss
      case .tapButton:
        guard let label else {
          throw CrampetError(
            code: .invalidArguments, message: "`tap_button` needs a `label`",
            hint: "Pass the button's label exactly as the alert shows it")
        }
        return .tapButton(label)
      }
    }
  }

  struct WaitFor: Decodable, Sendable {
    enum State: String, Decodable, Sendable { case visible, gone }
    let text: String?
    let ref: String?
    let state: State?
    let timeoutMs: Int?

    enum CodingKeys: String, CodingKey {
      case text, ref, state
      case timeoutMs = "timeout_ms"
    }
  }

  struct Relaunch: Decodable, Sendable {
    let clearState: Bool?

    enum CodingKeys: String, CodingKey { case clearState = "clear_state" }
  }

  /// How long `handle_alert` waits for a prompt: one that a tap just caused can take a moment.
  private static let alertWait: Duration = .seconds(3)

  /// How long `long_press` holds in milliseconds: `standard` unless told otherwise, within `range`.
  private static let holdMs = (standard: 1000, range: 300...5000)

  /// How long `wait_for` waits in milliseconds: `standard` unless told otherwise, within `range`.
  private static let waitMs = (standard: 5000, range: 0...30_000)

  /// How long `relaunch` waits for the app to be in the foreground again.
  private static let relaunchWait: Duration = .seconds(10)

  /// The tools that move around the app and look at it beyond `observe`; `relaunch` only when the
  /// host can launch the app.
  func navigationTools() throws -> [AgentTool] {
    let (session, dangerous) = (session, dangerousLabels)
    var tools: [AgentTool] = [
      try AgentTool(
        name: "screenshot",
        description: """
          Returns a picture of the screen, for what `observe` can't show (images, colours, \
          layout). Costs far more than `observe`: look there first.
          """,
        inputSchema: Self.noArguments, arguments: Empty.self
      ) { [self] _ in
        let frame = try await screenshot(scale: 0.5)
        return ToolOutput(
          text: "Screenshot, \(Int(frame.size.width))×\(Int(frame.size.height)) pixels.",
          image: .init(data: frame.jpeg, mimeType: "image/jpeg"))
      },
      try AgentTool(
        name: "long_press",
        description: """
          Presses an element by its ref from the most recent screen and holds it (default \
          \(Self.holdMs.standard) ms), e.g. to open a context menu. Returns the screen once it \
          settles.
          """,
        inputSchema: Self.refSchema(
          extra: """
            ,"duration_ms":{"type":"integer","minimum":\(Self.holdMs.range.lowerBound),\
            "maximum":\(Self.holdMs.range.upperBound)}
            """),
        arguments: LongPress.self
      ) { [self] arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        let held = try Self.duration(
          arguments.durationMs ?? Self.holdMs.standard, in: Self.holdMs.range)
        let report = try await traced(.longPress, on: ref) {
          try await dangerous.attempt("long-press \(ref)") { attempt in
            try await session.longPress(ref, for: held) { try attempt.check($0) }
          }
        }
        return .text("Long-pressed \(ref). " + Self.describe(report))
      },
      try AgentTool(
        name: "scroll",
        description: """
          Scrolls so that content `direction` of what's shown comes into view: `down` reveals \
          what's below. Scrolls the main scroll view, or the element `ref` if given. Returns the \
          screen once it settles; "nothing visible changed" means the content ended.
          """,
        inputSchema: Self.gestureSchema, arguments: Gesture.self
      ) { [self] arguments in
        let report = try await traced(
          .scroll(direction: arguments.direction), on: arguments.element
        ) {
          try await session.scroll(arguments.direction, in: arguments.element)
        }
        return .text("Scrolled \(arguments.direction.rawValue). " + Self.describe(report))
      },
      try AgentTool(
        name: "swipe",
        description: """
          Swipes in the direction the finger moves (`left` over a row reveals its actions; `down` \
          over a sheet dismisses it), through the middle of the screen or of the element `ref`. To \
          read further down a list use `scroll`. Returns the screen once it settles.
          """,
        inputSchema: Self.gestureSchema, arguments: Gesture.self
      ) { [self] arguments in
        let report = try await traced(.swipe(direction: arguments.direction), on: arguments.element)
        {
          try await session.swipe(arguments.direction, in: arguments.element)
        }
        return .text("Swiped \(arguments.direction.rawValue). " + Self.describe(report))
      },
      try AgentTool(
        name: "back",
        description: """
          Goes back one screen with the navigation bar's back button. Returns the screen once it \
          settles. A screen without one (a sheet, the first screen) is an error: close it with \
          its own button.
          """,
        inputSchema: Self.noArguments, arguments: Empty.self
      ) { [self] _ in
        let report = try await traced({ _ in .back }, on: { $0.backButton?.ref }) {
          try await session.back()
        }
        return .text("Went back. " + Self.describe(report))
      },
      try AgentTool(
        name: "handle_alert",
        description: """
          Answers the alert or system prompt showing (a permission request, "Save Password?"), \
          waiting a few seconds for one. `accept` presses the agreeing button, `dismiss` the \
          declining one, `tap_button` the one labelled `label`. An alert of the app itself is \
          also in `observe`, with refs. Returns the screen once it settles.
          """,
        inputSchema: """
          {"type":"object","properties":{"action":{"type":"string","enum":["accept","dismiss",\
          "tap_button"]},"label":{"type":"string","minLength":1}},"required":["action"],\
          "additionalProperties":false}
          """,
        arguments: Alert.self
      ) { [self] arguments in
        let action = try arguments.deviceAction()
        let answer = arguments.action.rawValue
        let report = try await traced(.handleAlert(response: .init(action))) {
          try await dangerous.attempt("answer the alert (\(answer))") {
            try await session.handleAlert(
              action, timeout: Self.alertWait, checking: try $0.check(answering: action))
          }
        }
        return .text("Answered the alert (\(answer)). " + Self.describe(report))
      },
      try AgentTool(
        name: "wait_for",
        description: """
          Waits until the on-screen `text` (a label or text exactly as `observe` shows it) or the \
          element `ref` is `visible` (the default) or `gone`, for up to `timeout_ms` (default \
          \(Self.waitMs.standard)). Returns the screen either way; says so when the wait timed out. \
          `text` is the sturdier of the two for `gone`.
          """,
        inputSchema: """
          {"type":"object","properties":{"text":{"type":"string","minLength":1},\
          "ref":\(Self.refProperty),"state":{"type":"string","enum":["visible","gone"]},\
          "timeout_ms":{"type":"integer","minimum":\(Self.waitMs.range.lowerBound),\
          "maximum":\(Self.waitMs.range.upperBound)}},"additionalProperties":false}
          """,
        arguments: WaitFor.self
      ) { [self] arguments in
        let timeoutMs = arguments.timeoutMs ?? Self.waitMs.standard
        let timeout = try Self.duration(timeoutMs, in: Self.waitMs.range)
        let (subject, isShown) = try arguments.condition()
        let gone = arguments.state == .gone
        let (now, other) = gone ? ("gone", "visible") : ("visible", "not visible")
        let state: InteractionTrace.Action.WaitState = gone ? .gone : .visible
        let report = try await traced(
          { .waitFor(state: state, text: arguments.text, waited: $0) }, on: arguments.target
        ) {
          try await session.waitUntil(timeout: timeout) { isShown($0) != gone }
        }
        let outcome =
          report.held
          ? "\(subject) is \(now)."
          : "Timed out after \(timeoutMs) ms: \(subject) is still \(other)."
        return .text("\(outcome) The screen is:\n\(Self.screen(report.snapshot))")
      },
    ]
    if let relauncher { tools.append(try relaunchTool(relauncher)) }
    return tools
  }

  private func relaunchTool(_ relauncher: any AppRelauncher) throws -> AgentTool {
    try AgentTool(
      name: "relaunch",
      description: """
        Quits the app and starts it again from its first screen. With `clear_state` it is \
        reinstalled first, so it forgets everything (login, settings, permissions). Returns \
        the screen it opens on.
        """,
      inputSchema: """
        {"type":"object","properties":{"clear_state":{"type":"boolean"}},\
        "additionalProperties":false}
        """,
      arguments: Relaunch.self
    ) { [self] arguments in
      let clearState = arguments.clearState ?? false
      try await traced(.relaunch(clearState: clearState)) {
        try await relauncher.relaunch(clearState: clearState)
        try await session.waitUntilForeground(timeout: Self.relaunchWait)
        return Relaunched()
      }
      let screen = Self.screen(try await session.observe())
      return .text(
        "Relaunched\(clearState ? " with a clean state" : ""). The screen is:\n\(screen)")
    }
  }

  static let noArguments = #"{"type":"object","properties":{},"additionalProperties":false}"#

  private static let gestureSchema = """
    {"type":"object","properties":{"direction":{"type":"string",\
    "enum":["up","down","left","right"]},"ref":\(refProperty)},"required":["direction"],\
    "additionalProperties":false}
    """

  /// `milliseconds` as a duration.
  ///
  /// - Throws: `INVALID_ARGS` outside `range`, which the schema states too.
  private static func duration(_ milliseconds: Int, in range: ClosedRange<Int>) throws -> Duration {
    guard range.contains(milliseconds) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "\(milliseconds) ms is out of range",
        hint: "Use \(range.lowerBound) to \(range.upperBound) ms")
    }
    return .milliseconds(milliseconds)
  }
}

extension DeviceTools.WaitFor {
  /// The element waited for on a screen: `ref`'s, else the first that shows `text`.
  fileprivate func target(on screen: Snapshot) -> ElementRef? {
    if let ref {
      ElementRef(rawValue: ref)
    } else {
      text.flatMap { screen.element(showing: $0)?.ref }
    }
  }

  /// What is waited for, named for the report, and whether a screen shows it.
  ///
  /// - Throws: `INVALID_ARGS` unless exactly one of `text` and `ref` is given.
  fileprivate func condition() throws -> (subject: String, isShown: @Sendable (Snapshot) -> Bool) {
    switch (text, ref) {
    case (let text?, nil):
      return ("\"\(text)\"", { $0.shows(text: text) })
    case (nil, let ref?):
      let ref = ElementRef(rawValue: ref)
      return ("\(ref)", { $0.shows(ref) })
    default:
      throw CrampetError(
        code: .invalidArguments, message: "Pass exactly one of `text` and `ref`",
        hint: "Use `text` to wait for something that isn't on the screen yet")
    }
  }
}

extension InteractionTrace.Action.AlertResponse {
  fileprivate init(_ action: DeviceAlert.Action) {
    self =
      switch action {
      case .accept: .accept
      case .dismiss: .dismiss
      case .tapButton(let label): .tap(button: label)
      }
  }
}
