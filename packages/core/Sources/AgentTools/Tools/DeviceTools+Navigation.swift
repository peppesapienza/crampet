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
  }

  struct Alert: Decodable, Sendable {
    enum Action: String, Decodable, Sendable {
      case accept, dismiss
      case tapButton = "tap_button"
    }
    let action: Action
    let label: String?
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
  private static let screenshotScale = 0.5
  private static let directions = #"{"type":"string","enum":["up","down","left","right"]}"#

  /// The tools that move around the app and look at it beyond `observe`; `relaunch` only when the
  /// host can launch the app.
  func navigationTools() throws -> [AgentTool] {
    let session = session
    var tools = [
      try AgentTool(
        name: "screenshot",
        description: """
          Returns a picture of the screen, for what `observe` can't show (images, colours, \
          layout). Costs far more than `observe`: look there first.
          """,
        inputSchema: Self.noArguments, arguments: Empty.self
      ) { _ in
        let frame = try await session.screenshot(scale: Self.screenshotScale)
        return ToolOutput(
          text: "Screenshot, \(Int(frame.size.width))×\(Int(frame.size.height)) pixels.",
          image: .init(data: frame.jpeg, mimeType: "image/jpeg"))
      },
      try AgentTool(
        name: "long_press",
        description: """
          Presses an element by its ref from the most recent screen and holds it (default 1000 \
          ms), e.g. to open a context menu. Returns the screen once it settles.
          """,
        inputSchema: Self.refSchema(
          extra: #","duration_ms":{"type":"integer","minimum":300,"maximum":5000}"#),
        arguments: LongPress.self
      ) { arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        let held = try Self.duration(arguments.durationMs, default: 1000, in: 300...5000)
        return .text(
          "Long-pressed \(ref). " + Self.describe(try await session.longPress(ref, for: held)))
      },
      try AgentTool(
        name: "scroll",
        description: """
          Scrolls so that content `direction` of what's shown comes into view: `down` reveals \
          what's below. Scrolls the main scroll view, or the element `ref` if given. Returns the \
          screen once it settles; "nothing visible changed" means the content ended.
          """,
        inputSchema: Self.gestureSchema, arguments: Gesture.self
      ) { arguments in
        let report = try await session.scroll(
          arguments.direction, in: arguments.ref.map(ElementRef.init(rawValue:)))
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
      ) { arguments in
        let report = try await session.swipe(
          arguments.direction, in: arguments.ref.map(ElementRef.init(rawValue:)))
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
      ) { _ in
        .text("Went back. " + Self.describe(try await session.back()))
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
      ) { arguments in
        let action: DeviceAlert.Action
        switch arguments.action {
        case .accept: action = .accept
        case .dismiss: action = .dismiss
        case .tapButton:
          guard let label = arguments.label else {
            throw CrampetError(
              code: .invalidArguments, message: "`tap_button` needs a `label`",
              hint: "Pass the button's label exactly as the alert shows it")
          }
          action = .tapButton(label)
        }
        let report = try await session.handleAlert(action, timeout: Self.alertWait)
        return .text("Answered the alert (\(arguments.action.rawValue)). " + Self.describe(report))
      },
      try AgentTool(
        name: "wait_for",
        description: """
          Waits until the on-screen `text` (a label or text exactly as `observe` shows it) or the \
          element `ref` is `visible` (the default) or `gone`, for up to `timeout_ms` (default \
          5000). Returns the screen either way; says so when the wait timed out. `text` is the \
          sturdier of the two for `gone`.
          """,
        inputSchema: """
          {"type":"object","properties":{"text":{"type":"string","minLength":1},\
          "ref":{"type":"string","pattern":"^e[0-9]+$"},"state":{"type":"string",\
          "enum":["visible","gone"]},"timeout_ms":{"type":"integer","minimum":0,\
          "maximum":30000}},"additionalProperties":false}
          """,
        arguments: WaitFor.self
      ) { arguments in
        let timeout = try Self.duration(arguments.timeoutMs, default: 5000, in: 0...30_000)
        let gone = arguments.state == .gone
        let (subject, isShown) = try arguments.condition()
        let report = try await session.waitUntil(timeout: timeout) { isShown($0) != gone }
        let outcome =
          report.held
          ? "\(subject) is \(gone ? "gone" : "visible")."
          : "Timed out after \(arguments.timeoutMs ?? 5000) ms: \(subject) is still \(gone ? "visible" : "not visible")."
        return .text("\(outcome) The screen is:\n\(report.snapshot.agentView().description)")
      },
    ]
    if let relauncher {
      tools.append(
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
        ) { arguments in
          let clearState = arguments.clearState ?? false
          try await relauncher.relaunch(clearState: clearState)
          try await session.waitUntilForeground(timeout: .seconds(10))
          let screen = try await session.observe().agentView().description
          return .text(
            "Relaunched\(clearState ? " with a clean state" : ""). The screen is:\n\(screen)")
        })
    }
    return tools
  }

  private static let noArguments =
    #"{"type":"object","properties":{},"additionalProperties":false}"#

  private static let gestureSchema = """
    {"type":"object","properties":{"direction":\(directions),\
    "ref":{"type":"string","pattern":"^e[0-9]+$"}},"required":["direction"],\
    "additionalProperties":false}
    """

  /// `milliseconds` (or `default`) as a duration.
  ///
  /// - Throws: `INVALID_ARGS` outside `range`, which the schema states too.
  private static func duration(_ milliseconds: Int?, default: Int, in range: ClosedRange<Int>)
    throws
    -> Duration
  {
    let value = milliseconds ?? `default`
    guard range.contains(value) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "\(value) ms is out of range",
        hint: "Use \(range.lowerBound) to \(range.upperBound) ms")
    }
    return .milliseconds(value)
  }
}

extension DeviceTools.WaitFor {
  /// What is waited for, named for the report, and whether a screen shows it.
  ///
  /// - Throws: `INVALID_ARGS` unless exactly one of `text` and `ref` is given.
  fileprivate func condition() throws -> (subject: String, isShown: @Sendable (Snapshot) -> Bool) {
    switch (text, ref) {
    case (let text?, nil):
      return ("\"\(text)\"", { $0.shows(text: text) })
    case (nil, let ref?):
      let ref = ElementRef(rawValue: ref)
      return ("\(ref)", { $0.element(ref) != nil })
    default:
      throw CrampetError(
        code: .invalidArguments, message: "Pass exactly one of `text` and `ref`",
        hint: "Use `text` to wait for something that isn't on the screen yet")
    }
  }
}

extension Snapshot {
  /// Whether an element on screen, the app's or a system surface's, has `text` as its text, label
  /// or value.
  fileprivate func shows(text: String) -> Bool {
    let queries = [
      ElementQuery(text: text), ElementQuery(label: text),
    ].compactMap(\.self)
    let screen = Rect(size: screen)
    return ([root] + system).lazy.flatMap(\.preOrder).contains { node in
      node.frame.intersection(screen) != nil
        && (node.value == text || queries.contains { $0.matches(node) })
    }
  }
}
