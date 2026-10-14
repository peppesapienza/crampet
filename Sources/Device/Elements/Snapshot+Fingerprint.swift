extension Snapshot {
  /// The fingerprint of the element `ref`; `nil` when it isn't in this snapshot. Its strings are
  /// this snapshot's: fingerprint a snapshot from `redactingSecrets` when a secret may have been
  /// typed (boundary 7).
  public func fingerprint(of ref: ElementRef) -> ElementFingerprint? {
    path(to: ref).map { ElementFingerprint(path: $0.nodes, isSystem: $0.isSystem) }
  }
}
