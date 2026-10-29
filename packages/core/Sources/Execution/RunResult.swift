import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// Where a step is in a run: its id, after the ids of the `runFlow` steps that called its flow
/// (`s1/s3` is step `s3` of the flow that step `s1` called). Empty for the top-level flow's
/// preconditions. The raw value, and the encoding, is the ids joined by `/`, as the event log and
/// the index spell it.
public struct StepPath: RawRepresentable, Hashable, Sendable, Codable, CustomStringConvertible {
  public let ids: [Step.ID]

  public init(_ ids: [Step.ID]) {
    self.ids = ids
  }

  public init(rawValue: String) {
    self.init(rawValue.split(separator: "/").map { Step.ID(rawValue: String($0)) })
  }

  public var rawValue: String { ids.map(\.rawValue).joined(separator: "/") }

  public static let preconditions = StepPath([])

  func appending(_ id: Step.ID) -> StepPath { StepPath(ids + [id]) }

  /// `s1/s3`, or `preconditions`.
  public var description: String {
    ids.isEmpty ? "preconditions" : rawValue
  }
}

/// What one step did. A `runFlow` step's result follows those of the called flow's steps.
public struct StepResult: Sendable, Hashable, Codable {
  public enum Status: String, Sendable, Codable {
    case passed
    case failed
    /// An `optional` step whose element didn't show in time.
    case skipped
  }

  /// Something worth knowing about a step that passed.
  public enum Warning: Sendable, Hashable, Codable {
    /// The selector didn't match but this fallback did: an early sign of drift.
    case selectorDrift(fallback: Int)
    /// The step acted, but nothing visible changed.
    case noEffect
    /// A known OS prompt showed while the step waited, and this button answered it (D15).
    case interruption(alert: DeviceAlert, pressed: String)
  }

  public let path: StepPath
  public let flowID: FlowID
  public let status: Status
  public let duration: Duration
  public let warnings: [Warning]
  /// Why it failed or was skipped.
  public let error: CrampetError?
  /// The screen after the step (D26); `nil` for a `runFlow` step, whose steps have their own.
  public let snapshot: Snapshot?
  /// PNG of the screen after the step, when the run takes one every step (D26).
  public let screenshot: Data?
}

/// One flow's run on one device: its steps and, when it didn't pass, where and why.
public struct RunResult: Sendable, Hashable, Codable {
  public enum Status: String, Sendable, Codable {
    case passed
    /// A step found the app not as the flow expects: the app or the flow may be wrong.
    case failed
    /// The run couldn't go on (the device, the driver, the launch): says nothing about the app.
    case error
  }

  public let flowID: FlowID
  public let status: Status
  public let duration: Duration
  public let steps: [StepResult]
  public let divergence: Divergence?
}

/// The step a run stopped at, with the evidence triage and healing start from
/// (docs/07-healing.md, Pipeline).
public struct Divergence: Sendable, Hashable, Codable {
  public let path: StepPath
  public let flowID: FlowID
  /// What the step is for; the flow's intent for a failure in its preconditions.
  public let intent: String
  public let error: CrampetError
  /// The screen it stopped on, when one could be taken.
  public let snapshot: Snapshot?
  /// PNG of that screen, when one could be taken.
  public let screenshot: Data?
  /// The app's state when the run stopped, when the driver could tell.
  public let appState: AppState?
  /// The app's crash report, when it wasn't running and one was written.
  public let crash: CrashReport?
}

/// What a run reports as it goes, for the session's event log and progress output.
public enum RunEvent: Sendable, Hashable {
  case stepStarted(StepPath, flowID: FlowID, intent: String)
  case stepFinished(StepResult)
}

/// One file of a run's evidence, named by the convention for a session's `artifacts/` folder
/// (D30): a folder per flow run, named after the flow, holding
/// - per step, its position in the run (three digits, so files sort in run order) and its step path
///   with nested calls joined by `~`, then `.snapshot.json` or `.png`: `004-s1~s3.png`;
/// - where the run stopped: `divergence.snapshot.json`, `divergence.png` and `crash.ips`.
///
/// A retry's folder will be `<flow-id>@<attempt>`.
public struct EvidenceFile: Sendable, Hashable {
  public enum Contents: Sendable, Hashable {
    /// To be written as JSON.
    case snapshot(Snapshot)
    case png(Data)
    /// A file to copy, such as a crash report.
    case copy(URL)
  }

  /// Relative to the session's `artifacts/` folder: `auth.login/004-s1~s3.png`.
  public let path: String
  public let contents: Contents

  /// What a file shows, for a reader of the session's folder that has only its path.
  public enum Kind: Sendable, Hashable {
    /// The screen after a step.
    case step
    /// The screen where the run stopped: `divergence.png`, `divergence.snapshot.json`.
    case divergence
    /// The app's crash report: `crash.ips`.
    case crash

    /// The kind of the file at `path`, under `artifacts/`.
    public init(path: String) {
      let name = path.split(separator: "/").last ?? ""
      self =
        if name.hasPrefix(EvidenceFile.divergence + ".") {
          .divergence
        } else if name == EvidenceFile.crash {
          .crash
        } else {
          .step
        }
    }
  }

  static let divergence = "divergence"
  static let crash = "crash.ips"
  static let snapshotSuffix = ".snapshot.json"
  static let screenshotSuffix = ".png"
  /// Joins a step path's ids in a file name.
  static let stepSeparator = "~"
}

extension FlowID {
  /// The folder of the flow's evidence under a session's `artifacts/` (D30).
  public var evidenceFolder: String { rawValue }
}

extension RunResult {
  /// The run's evidence, named by convention (D30), in run order.
  public var evidenceFiles: [EvidenceFile] {
    let folder = flowID.evidenceFolder
    var files: [EvidenceFile] = []
    for (index, step) in steps.enumerated() {
      let name = "\(folder)/\(step.evidenceName(position: index + 1))"
      if let snapshot = step.snapshot {
        files.append(
          EvidenceFile(path: name + EvidenceFile.snapshotSuffix, contents: .snapshot(snapshot)))
      }
      if let screenshot = step.screenshot {
        files.append(
          EvidenceFile(path: name + EvidenceFile.screenshotSuffix, contents: .png(screenshot)))
      }
    }
    if let divergence {
      let name = "\(folder)/\(EvidenceFile.divergence)"
      if let snapshot = divergence.snapshot {
        files.append(
          EvidenceFile(path: name + EvidenceFile.snapshotSuffix, contents: .snapshot(snapshot)))
      }
      if let screenshot = divergence.screenshot {
        files.append(
          EvidenceFile(path: name + EvidenceFile.screenshotSuffix, contents: .png(screenshot)))
      }
      if let crash = divergence.crash {
        files.append(
          EvidenceFile(path: "\(folder)/\(EvidenceFile.crash)", contents: .copy(crash.file)))
      }
    }
    return files
  }
}

extension StepResult {
  /// `004-s1~s3`: the step's position in the run, then its path (D30).
  fileprivate func evidenceName(position: Int) -> String {
    let number = String(position)
    let padded = String(repeating: "0", count: max(3 - number.count, 0)) + number
    return padded + "-" + path.ids.map(\.rawValue).joined(separator: EvidenceFile.stepSeparator)
  }
}

extension StepResult.Warning {
  /// With secrets' values shown as `${secrets.NAME}` in the texts of an answered alert.
  public func redacting(_ redaction: SecretRedaction) -> StepResult.Warning {
    switch self {
    case .interruption(let alert, let pressed):
      .interruption(alert: alert.redacting(redaction), pressed: redaction.redacting(pressed))
    case .selectorDrift, .noEffect:
      self
    }
  }
}
