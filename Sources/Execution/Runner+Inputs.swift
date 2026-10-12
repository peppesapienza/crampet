import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// The app a run drives: its id, and the build that `clearState` reinstalls.
public struct AppUnderTest: Sendable, Hashable {
  /// The bundle id on iOS.
  public let appID: String
  /// The installable build (a `.app` bundle on iOS).
  public let build: URL

  public init(appID: String, build: URL) {
    self.appID = appID
    self.build = build
  }
}

/// Where `runFlow` finds the flows it calls. The project's flow repository implements it.
public protocol FlowSource: Sendable {
  /// - Throws: `FLOW_INVALID` when there's no flow with `id`.
  func flow(_ id: FlowID) async throws -> Flow
}

/// The values of a flow's `${…}` (docs/04-flow-format.md, Variables): `vars` from the environment
/// file and `--var`, the run's built-ins, and secrets, fetched only when a step types one.
public struct Variables: Sendable {
  public let values: [String: String]
  public let runID: String
  public let timestamp: String
  public let platform: Platform
  private let secret: @Sendable (String) async throws -> String

  /// - Parameter secret: the value of `${secrets.NAME}`; `SECRET_NOT_FOUND` when there's none.
  public init(
    values: [String: String], runID: String, timestamp: String, platform: Platform,
    secret: @escaping @Sendable (String) async throws -> String
  ) {
    self.values = values
    self.runID = runID
    self.timestamp = timestamp
    self.platform = platform
    self.secret = secret
  }

  /// The value of a variable that isn't a secret: selectors, assertions and `runFlow` vars can't
  /// hold secrets (the flow reader refuses them).
  func value(_ variable: Template.Variable) throws -> String {
    switch variable {
    case .value(let name):
      guard let value = values[name] else {
        throw CrampetError(
          code: .invalidArguments, message: "${vars.\(name)} has no value",
          hint: "Set it in the environment file or pass --var \(name)=…")
      }
      return value
    case .secret(let name):
      throw CrampetError(
        code: .internal, message: "${secrets.\(name)} reached a place secrets can't go")
    case .runID: return runID
    case .runTimestamp: return timestamp
    case .platform: return platform.rawValue
    }
  }

  /// The values of the secrets `template` uses, by name.
  func secrets(in template: Template) async throws -> [String: String] {
    var secrets: [String: String] = [:]
    for case .variable(.secret(let name)) in template.parts where secrets[name] == nil {
      secrets[name] = try await secret(name)
    }
    return secrets
  }

  /// `template` with every variable replaced, secrets from `secrets` (see `secrets(in:)`). The
  /// result may hold a secret, so it's only typed or passed to the app, never logged.
  func resolve(_ template: Template, secrets: [String: String]) throws -> String {
    try template.resolved { variable in
      if case .secret(let name) = variable, let value = secrets[name] { return value }
      return try value(variable)
    }
  }

  /// For a called flow: these, with `overrides` replacing `vars` of the same name.
  func overriding(_ overrides: [String: String]) -> Variables {
    Variables(
      values: values.merging(overrides) { $1 }, runID: runID, timestamp: timestamp,
      platform: platform, secret: secret)
  }
}

extension Runner {
  public struct Configuration: Sendable {
    /// When a run takes screenshots (D26). Every step keeps its snapshot either way.
    public enum Screenshots: String, Sendable, CaseIterable {
      /// Only of the screen a flow failed on.
      case divergence
      /// After every step, too.
      case everyStep
    }

    /// How long a step waits for its element when it has no `timeoutMs` (D14).
    public let defaultTimeout: Duration
    /// The OS prompts to answer while a step waits (D15): the platform's own, which its adapter
    /// knows (`XCUITestUIDriver.systemInterruptions` on iOS), and the project's, from
    /// `crampet.yaml`. The runner knows none itself.
    public let interruptions: [Interruption]
    public let screenshots: Screenshots
    /// How long the session waits for the screen to settle after an action (D9).
    public let settleTimeout: Duration
    /// How often waits look at the screen at first.
    public let pollInterval: Duration

    public init(
      defaultTimeout: Duration = .seconds(10), interruptions: [Interruption] = [],
      screenshots: Screenshots = .divergence, settleTimeout: Duration = .seconds(3),
      pollInterval: Duration = .milliseconds(250)
    ) {
      self.defaultTimeout = defaultTimeout
      self.interruptions = interruptions
      self.screenshots = screenshots
      self.settleTimeout = settleTimeout
      self.pollInterval = pollInterval
    }
  }
}
