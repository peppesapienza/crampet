import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation

/// What `crampet author` asks for, and the app's Author screen: the journey, the environment its
/// values come from, the device, how the app launches and where the flow is saved.
public struct AuthoringRequest: Sendable, Hashable {
  /// The user journey, in words.
  public var intent: String
  /// An environment `crampet.yaml` declares: the plan's variables and secrets come from it.
  public var environment: String?
  /// A simulator to use, by id, instead of the model `crampet.yaml` pins.
  public var device: DeviceID?
  /// `nil` for `crampet.yaml`'s (D29).
  public var locale: DeviceLocale?
  /// Passed to the app on every launch, the draft's `launchApp` included.
  public var launchArguments: [String]
  /// The saved flow's id; one made from the intent (`authored.<words>`) when `nil`.
  public var flowID: FlowID?
  /// A model per role for this session (`--model`), over `agents.<role>.model`: an alias or an id.
  public var models: [ProjectConfig.AgentRole: String]

  public init(
    intent: String, environment: String? = nil, device: DeviceID? = nil,
    locale: DeviceLocale? = nil, launchArguments: [String] = [], flowID: FlowID? = nil,
    models: [ProjectConfig.AgentRole: String] = [:]
  ) {
    self.intent = intent
    self.environment = environment
    self.device = device
    self.locale = locale
    self.launchArguments = launchArguments
    self.flowID = flowID
    self.models = models
  }
}

/// An authoring session that has started: what `startAuthoring` returns. Its progress, and what
/// it waits for, are the session's events (`Engine.events(_:from:)`).
public struct AuthoringHandle: Sendable, Hashable {
  public let session: SessionID
  /// The session's folder: `events.ndjson`, `trace.json` and the evidence in `artifacts/`.
  public let folder: SessionFiles
  /// The id the flow is saved under.
  public let flowID: FlowID
}

/// The human's answer to what an authoring session waits for (`Engine.reply`), in the state that
/// takes it: the plan's review, the Operator's question, the recording's review, the save.
public enum AuthoringReply: Sendable, Hashable {
  /// The whole plan, edited, answers to its questions included (D52).
  case editPlan(SessionEvent.PlanRecord)
  case revisePlan(feedback: String)
  case approvePlan
  /// The answer to the Operator's question; `confirming` allows, once each, the dangerous labels
  /// its question named (`questionAsked`'s `confirms`).
  case answer(String, confirming: Bool = false)
  case rejectRecording(feedback: String)
  case approveRecording
  /// Writes the verified draft to the project's flows.
  case save
}

extension AuthoringReply {
  /// Allows the dangerous labels the Operator's question named, once each. The app and the CLI
  /// both send these words, so the Operator hears the same answer from either.
  public static let allowOnce = AuthoringReply.answer("Yes, go ahead.", confirming: true)

  /// Refuses the dangerous action; a reason, when given, lets the Operator find another way.
  public static func decline(reason: String? = nil) -> AuthoringReply {
    let reason = reason?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    return .answer(reason.isEmpty ? "No, don't do that." : "No. \(reason)", confirming: false)
  }
}
