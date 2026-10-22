extension AsyncSequence {
  /// The first `count` elements; breaking out of the loop ends a stream that is polling.
  package func take(_ count: Int) async throws -> [Element] {
    var taken: [Element] = []
    guard count > 0 else { return taken }
    for try await element in self {
      taken.append(element)
      if taken.count == count { break }
    }
    return taken
  }
}
