import CrampetExecution

extension RunProgress.Flow {
  /// The evidence to look at first, as paths under `artifacts/`: the files left where the flow
  /// stopped (the screen, the snapshot, the crash report, D30), then its folder, ending in `/`,
  /// when its steps left files of their own. What `crampet run`'s summary and its JUnit report
  /// name.
  public var evidence: [String] {
    let stopped = artifacts.filter { EvidenceFile.Kind(path: $0) != .step }
    let steps = stopped.count < artifacts.count ? [id.evidenceFolder + "/"] : []
    return stopped + steps
  }

  /// `evidence` as full paths in the session's `folder`.
  public func evidence(in folder: SessionFiles) -> [String] {
    evidence.map { folder.artifacts.appending(path: $0).path(percentEncoded: false) }
  }
}
