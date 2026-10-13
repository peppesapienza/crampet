extension Snapshot {
  /// The fingerprint of the element `ref`; `nil` when it isn't in this snapshot. Its strings are
  /// this snapshot's: fingerprint a snapshot from `redactingSecrets` when a secret may have been
  /// typed (boundary 7).
  public func fingerprint(of ref: ElementRef) -> ElementFingerprint? {
    if let path = root.path(to: ref) {
      // The application itself isn't anyone's ancestor.
      return ElementFingerprint(
        path[path.count - 1], ancestors: Array(path.dropLast().dropFirst()), isSystem: false)
    }
    for surface in system {
      if let path = surface.path(to: ref) {
        return ElementFingerprint(
          path[path.count - 1], ancestors: Array(path.dropLast()), isSystem: true)
      }
    }
    return nil
  }
}

extension ElementNode {
  /// The nodes from this one down to the node with `ref`, both included; `nil` when it isn't in
  /// this subtree.
  fileprivate func path(to ref: ElementRef) -> [ElementNode]? {
    if self.ref == ref { return [self] }
    for child in children {
      if let path = child.path(to: ref) { return [self] + path }
    }
    return nil
  }
}
