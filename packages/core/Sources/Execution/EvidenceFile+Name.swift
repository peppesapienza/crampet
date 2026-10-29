import CrampetFlows
import CrampetPrimitives

extension EvidenceFile {
  /// What a run's evidence path says by its D30 name alone: whose it is and what it shows. Readers
  /// of a session's folder (the app, last-green lookups) use it, so the convention is read in one
  /// place, as `evidenceFiles` writes it in one.
  public struct Name: Hashable, Sendable {
    public enum Format: Hashable, Sendable {
      case snapshot
      case screenshot
      case crashReport
    }

    public let flowID: FlowID
    /// 1 for the flow's first run; `<flow-id>@<attempt>` names a retry's folder.
    public let attempt: Int
    /// Its step's position in the flow's run, from 1; `nil` where the run stopped.
    public let position: Int?
    /// `nil` where the run stopped: the result's `stoppedAt` says which step that was.
    public let step: StepPath?
    public let kind: Kind
    public let format: Format

    /// `nil` for a path D30 doesn't name, such as `driver.log`.
    public init?(path: String) {
      let parts = path.split(separator: "/", omittingEmptySubsequences: false)
      guard parts.count == 2, !parts[0].isEmpty else { return nil }
      let folder = parts[0].split(separator: "@", maxSplits: 1)
      if folder.count == 2 {
        guard let attempt = Int(folder[1]), attempt >= 1 else { return nil }
        self.attempt = attempt
      } else {
        attempt = 1
      }
      flowID = FlowID(rawValue: String(folder[0]))
      let name = String(parts[1])
      kind = Kind(path: path)
      let stem: Substring
      if name == EvidenceFile.crash {
        format = .crashReport
        stem = ""
      } else if name.hasSuffix(EvidenceFile.snapshotSuffix) {
        format = .snapshot
        stem = name.dropLast(EvidenceFile.snapshotSuffix.count)
      } else if name.hasSuffix(EvidenceFile.screenshotSuffix) {
        format = .screenshot
        stem = name.dropLast(EvidenceFile.screenshotSuffix.count)
      } else {
        return nil
      }
      switch kind {
      case .divergence, .crash:
        position = nil
        step = nil
      case .step:
        let numbered = stem.split(separator: "-", maxSplits: 1)
        guard numbered.count == 2, numbered[0].count >= 3, let position = Int(numbered[0]),
          position >= 1, !numbered[1].isEmpty
        else { return nil }
        self.position = position
        step = StepPath(
          numbered[1].split(separator: EvidenceFile.stepSeparator).map {
            Step.ID(rawValue: String($0))
          })
      }
    }
  }
}
