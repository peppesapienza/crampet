extension [String] {
  /// `a`, `a and b`, `a, b and c`: several names in a message.
  public var listed: String {
    guard let last, count > 1 else { return first ?? "" }
    return dropLast().joined(separator: ", ") + " and " + last
  }
}
