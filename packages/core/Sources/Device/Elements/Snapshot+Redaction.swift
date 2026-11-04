import CrampetPrimitives

extension Snapshot {
  /// With the value of each of `secrets` (by name) shown as `${secrets.NAME}` wherever it appears:
  /// a field shows what was typed into it unless the app masks it, so a snapshot taken after a
  /// secret was typed can't leave the process as it is (boundary 7).
  public func redactingSecrets(_ secrets: [String: String]) -> Snapshot {
    let redaction = SecretRedaction(secrets)
    guard !redaction.isEmpty else { return self }
    let redact = redaction.redacting
    return Snapshot(
      generation: generation, appID: appID, root: root.mappingStrings(redact),
      system: system.map { $0.mappingStrings(redact) }, screen: screen, takenAt: takenAt)
  }

  /// The names of `secrets` whose values appear in it, where `redactingSecrets` would replace them,
  /// sorted.
  public func secretsShown(_ secrets: [String: String]) -> [String] {
    secrets.filter { !$0.value.isEmpty && shows($0.value) }.keys.sorted()
  }

  private func shows(_ text: String) -> Bool {
    root.containsString { $0.contains(text) }
      || system.contains { $0.containsString { $0.contains(text) } }
  }
}

extension ElementNode {
  /// This node and its descendants with every string attribute passed through `transform`.
  fileprivate func mappingStrings(_ transform: (String) -> String) -> ElementNode {
    ElementNode(
      ref: ref, role: role, nativeType: nativeType, identifier: identifier.map(transform),
      label: label.map(transform), text: text.map(transform), value: value.map(transform),
      placeholder: placeholder.map(transform), frame: frame, traits: traits,
      children: children.map { $0.mappingStrings(transform) })
  }

  /// Whether a string attribute of this node or a descendant (those `mappingStrings` maps)
  /// satisfies `predicate`, stopping at the first.
  fileprivate func containsString(where predicate: (String) -> Bool) -> Bool {
    [identifier, label, text, value, placeholder].contains { $0.map(predicate) ?? false }
      || children.contains { $0.containsString(where: predicate) }
  }
}
