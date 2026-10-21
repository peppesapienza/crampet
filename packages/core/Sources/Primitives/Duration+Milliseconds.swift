extension Duration {
  /// Whole milliseconds, rounded down: how wire formats and flow files spell a duration.
  public var milliseconds: Int {
    Int(components.seconds) * 1000 + Int(components.attoseconds / 1_000_000_000_000_000)
  }
}
