import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import Foundation

/// What `crampet run` asks for, and the app's Run button: which flows, in which environment, on
/// which device, and where the evidence goes. Every option has the default a plain `crampet run`
/// uses.
public struct RunRequest: Sendable, Hashable {
  /// `--flow`: the flows with these ids. With `tags`, the flows that match either; every flow
  /// when both are empty.
  public var flows: [FlowID]
  /// `--tag`: the flows with one of these tags.
  public var tags: [String]
  /// `--env`: an environment `crampet.yaml` declares; `nil` runs without one (D41).
  public var environment: String?
  /// `--var NAME=value`: these `${vars.NAME}` win over the environment's (D40).
  public var variables: [String: String]
  /// `--locale`: the device's language and region; `nil` for `crampet.yaml`'s (D29).
  public var locale: DeviceLocale?
  /// A simulator to run on, by id, instead of the model `crampet.yaml` names.
  public var device: DeviceID?
  /// `--heal`: only `off` for now; the run never calls an agent then (boundary 4).
  public var heal: Run.HealMode
  public var trigger: Run.Trigger
  /// `--artifacts-dir`: the session's folder goes in this directory (`<dir>/<sessionId>/`), for CI
  /// to upload, instead of the machine's store.
  public var artifactsDirectory: URL?

  public init(
    flows: [FlowID] = [], tags: [String] = [], environment: String? = nil,
    variables: [String: String] = [:], locale: DeviceLocale? = nil, device: DeviceID? = nil,
    heal: Run.HealMode = .off, trigger: Run.Trigger = .cli, artifactsDirectory: URL? = nil
  ) {
    self.flows = flows
    self.tags = tags
    self.environment = environment
    self.variables = variables
    self.locale = locale
    self.device = device
    self.heal = heal
    self.trigger = trigger
    self.artifactsDirectory = artifactsDirectory
  }
}

/// A run session that has started: what `startRun` returns. Its progress and results are the
/// session's events (`Engine.events(_:from:)`).
public struct RunHandle: Sendable, Hashable {
  public let session: SessionID
  /// The run's id. The index has the run only once the device is ready (`runStarted`): a session
  /// whose build or device fails ends with no run.
  public let run: RunID
  /// The session's folder: `events.ndjson` and the evidence in `artifacts/`.
  public let folder: SessionFiles
  /// The flows it runs, in order.
  public let flows: [FlowID]
  /// The flows the selection picked that can't run in the run's environment (D41): skipped, not
  /// failed.
  public let skipped: [FlowLibrary.Restriction]
}

/// Where a session keeps its files: its event log and its evidence (D30, D42). Engine's own value,
/// so the app and the CLI never import Persistence (ADR-0015).
public struct SessionFiles: Sendable, Hashable {
  public let url: URL

  public init(url: URL) {
    self.url = url
  }

  init(_ folder: SessionFolder) {
    self.init(url: folder.url)
  }

  /// The append-only event log, the source of truth for the session.
  public var events: URL { SessionFolder(url: url).events }
  /// Screenshots, snapshots, crash reports and other evidence, named by D30 for a run.
  public var artifacts: URL { SessionFolder(url: url).artifacts }
}

/// An event of a session with its number and time, as its `events.ndjson` holds it (D42).
public typealias SessionEntry = EventLog<SessionEvent>.Entry
