import CrampetDevice
import CrampetPrimitives
import Foundation

/// One execution of a selection of flows against one build on one device. Its flows' results are
/// recorded as they finish (`RunRepository.append`); a finished run is immutable.
public struct Run: Sendable, Hashable, Codable {
  public enum Status: String, Sendable, Codable {
    case running
    /// Every selected flow ran, whatever their results.
    case completed
    /// The run couldn't go on: the build, the device or the driver failed.
    case error
    case cancelled
  }

  /// How the run was started.
  public enum Trigger: String, Sendable, Codable {
    case cli
    case app
    case ci
  }

  /// What the run did with failures, as `crampet.yaml` `healing.mode` spells it
  /// (docs/07-healing.md); Engine maps Healing's mode to it.
  public enum HealMode: String, Sendable, Codable {
    case off
    case propose
    case auto
  }

  /// The source the app was built from, when the project is a git repo.
  public struct Revision: Sendable, Hashable, Codable {
    /// The commit at `HEAD`.
    public let commit: String
    /// Whether the working tree had changes the commit doesn't hold.
    public let isDirty: Bool

    public init(commit: String, isDirty: Bool) {
      self.commit = commit
      self.isDirty = isDirty
    }
  }

  /// What a run is pinned to: where it ran, what it ran against and how it was started. Triage
  /// reads it (an `environment` failure, "fails only on iOS 26"), and so does the code surgeon
  /// ("the last green build", docs/07-healing.md).
  public struct Setup: Sendable, Hashable, Codable {
    public let platform: Platform
    /// The device's model, e.g. `iPhone 17`; not its id, which means nothing on another machine.
    public let deviceName: String
    /// The device's OS, e.g. `iOS`.
    public let osName: String
    public let osVersion: OSVersion
    public let locale: DeviceLocale
    /// The fingerprint of the app it ran, a hash of the built app (D47), when it built one.
    public let build: String?
    public let revision: Revision?
    public let trigger: Trigger
    /// The project environment the run used, e.g. `staging`.
    public let environment: String?
    public let healMode: HealMode

    public init(
      platform: Platform, deviceName: String, osName: String, osVersion: OSVersion,
      locale: DeviceLocale, build: String?, revision: Revision?, trigger: Trigger,
      environment: String?, healMode: HealMode
    ) {
      self.platform = platform
      self.deviceName = deviceName
      self.osName = osName
      self.osVersion = osVersion
      self.locale = locale
      self.build = build
      self.revision = revision
      self.trigger = trigger
      self.environment = environment
      self.healMode = healMode
    }
  }

  public let id: RunID
  public let projectID: ProjectID
  /// The run session whose folder holds the run's event log and evidence.
  public let sessionID: SessionID
  public let setup: Setup
  public let startedAt: Date
  public let status: Status
  /// `nil` while it runs.
  public let finishedAt: Date?

  public init(
    id: RunID = RunID(), projectID: ProjectID, sessionID: SessionID, setup: Setup,
    startedAt: Date, status: Status = .running, finishedAt: Date? = nil
  ) {
    self.id = id
    self.projectID = projectID
    self.sessionID = sessionID
    self.setup = setup
    self.startedAt = startedAt
    self.status = status
    self.finishedAt = finishedAt
  }
}
