import CrampetPrimitives

extension Step {
  /// What a step does: M1's core set (D13). The rest of the v0 actions come later, each with its
  /// runner support.
  public enum Action: Hashable, Sendable {
    case launchApp(AppLaunch)
    case tapOn(Target)
    case inputText(InputText)
    case hideKeyboard
    case scrollUntilVisible(ScrollUntilVisible)
    /// Wait for an element to show or go, when no action on it follows.
    case waitFor(WaitFor)
    case assertVisible(ElementSelector)
    case assertNotVisible(ElementSelector)
    case assertText(AssertText)
    /// Answer an alert that's part of the journey. OS noise is the runner's (D15).
    case handleAlert(AlertResponse)
    /// Run another flow here, e.g. sign-in.
    case runFlow(RunFlow)

    /// Which action it is; the raw value is its key in a flow file.
    public enum Kind: String, CaseIterable, Sendable, CodingKey {
      case launchApp, tapOn, inputText, hideKeyboard, scrollUntilVisible, waitFor, assertVisible,
        assertNotVisible, assertText, handleAlert, runFlow
    }

    public var kind: Kind {
      switch self {
      case .launchApp: .launchApp
      case .tapOn: .tapOn
      case .inputText: .inputText
      case .hideKeyboard: .hideKeyboard
      case .scrollUntilVisible: .scrollUntilVisible
      case .waitFor: .waitFor
      case .assertVisible: .assertVisible
      case .assertNotVisible: .assertNotVisible
      case .assertText: .assertText
      case .handleAlert: .handleAlert
      case .runFlow: .runFlow
      }
    }

    /// Checks the app's state rather than changing it. Heals may not weaken these (boundary 6).
    public var isAssertion: Bool {
      switch self {
      case .assertVisible, .assertNotVisible, .assertText: true
      default: false
      }
    }

    /// Waits for an element or an alert, so `timeoutMs` applies (D14).
    var waits: Bool {
      switch self {
      case .tapOn, .waitFor, .assertVisible, .assertNotVisible, .assertText, .handleAlert: true
      case .inputText(let input): input.target != nil
      case .launchApp, .hideKeyboard, .scrollUntilVisible, .runFlow: false
      }
    }

    /// The element a step acts on, with the selectors to fall back to, for the steps that act on
    /// one.
    public var target: Target? {
      switch self {
      case .tapOn(let target): target
      case .inputText(let input): input.target
      case .scrollUntilVisible(let scroll): scroll.target
      case .waitFor, .assertVisible, .assertNotVisible, .assertText, .launchApp, .hideKeyboard,
        .handleAlert, .runFlow:
        nil
      }
    }

    /// The main selector of a step that finds an element.
    public var selector: ElementSelector? {
      switch self {
      case .tapOn, .inputText, .scrollUntilVisible: target?.selector
      case .waitFor(let wait): wait.selector
      case .assertVisible(let selector), .assertNotVisible(let selector): selector
      case .assertText(let assertion): assertion.selector
      case .launchApp, .hideKeyboard, .handleAlert, .runFlow: nil
      }
    }
  }

  /// The element an action acts on: `selector`, else the first of `fallbacks` that matches. A
  /// fallback hit passes with a warning ("selector drift").
  public struct Target: Hashable, Sendable {
    public let selector: ElementSelector
    public let fallbacks: [ElementSelector]

    public init(_ selector: ElementSelector, fallbacks: [ElementSelector] = []) {
      self.selector = selector
      self.fallbacks = fallbacks
    }
  }

  public struct InputText: Hashable, Sendable {
    public enum Mode: String, Hashable, Sendable, CaseIterable {
      /// Clear the field, then type.
      case replace
      case append

      public static let `default` = Self.replace
    }

    /// The field to type into; `nil` types into the focused one.
    public let target: Target?
    /// May use `${secrets.…}`: the runner types it and logs it redacted.
    public let text: Template
    public let mode: Mode

    public init(into target: Target?, text: Template, mode: Mode = .default) {
      self.target = target
      self.text = text
      self.mode = mode
    }
  }

  public struct ScrollUntilVisible: Hashable, Sendable {
    public enum Direction: String, Hashable, Sendable, CaseIterable {
      case up, down, left, right

      public static let `default` = Self.down
    }

    public static let defaultMaxScrolls = 10

    public let target: Target
    /// Which way the content moves into view: `down` scrolls towards the end of a list.
    public let direction: Direction
    public let maxScrolls: Int

    /// - Throws: `FLOW_INVALID` unless `maxScrolls` is at least 1.
    public init(
      _ target: Target, direction: Direction = .default, maxScrolls: Int = Self.defaultMaxScrolls
    ) throws {
      self.target = target
      self.direction = direction
      self.maxScrolls = maxScrolls
      guard maxScrolls >= 1 else {
        throw CrampetError.flowInvalid("`maxScrolls` must be at least 1")
      }
    }
  }

  public struct WaitFor: Hashable, Sendable {
    public enum State: String, Hashable, Sendable, CaseIterable {
      case visible, absent

      public static let `default` = Self.visible
    }

    public let selector: ElementSelector
    public let state: State

    public init(_ selector: ElementSelector, state: State = .default) {
      self.selector = selector
      self.state = state
    }
  }

  public struct AssertText: Hashable, Sendable {
    public let selector: ElementSelector
    /// What the element's text must be (`equals`), contain or match.
    public let expected: ElementSelector.TextMatch

    /// - Throws: `FLOW_INVALID` for a secret in `expected`: assertions are logged.
    public init(_ selector: ElementSelector, _ expected: ElementSelector.TextMatch) throws {
      self.selector = selector
      self.expected = expected
      if expected.containsSecret {
        throw CrampetError.flowInvalid("An assertion can't use ${secrets.…}")
      }
    }
  }

  /// How to answer an alert (system or the app's own).
  public enum AlertResponse: Hashable, Sendable {
    /// The agreeing button (Allow, OK…).
    case accept
    /// The declining button (Don't Allow, Cancel…).
    case dismiss
    case tap(String)
  }

  public struct RunFlow: Hashable, Sendable {
    public let ref: FlowID
    public let vars: [String: Template]

    /// - Throws: `FLOW_INVALID` for a malformed `ref`, a bad variable name, or a secret passed as
    ///   a var (the called flow would log it).
    public init(_ ref: FlowID, vars: [String: Template] = [:]) throws {
      self.ref = ref
      self.vars = vars
      guard ref.isWellFormed else {
        throw CrampetError.flowInvalid("`\(ref)` isn't a valid flow id")
      }
      for (name, value) in vars {
        guard (try? Template.Variable("vars.\(name)")) != nil else {
          throw CrampetError.flowInvalid("`\(name)` isn't a valid variable name")
        }
        if value.containsSecret {
          throw CrampetError.flowInvalid(
            "`runFlow` can't pass ${secrets.…} as a var",
            hint: "The called flow can read the secret itself")
        }
      }
    }
  }
}
