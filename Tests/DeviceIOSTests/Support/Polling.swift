/// Calls `check` every `interval` until it returns a value or `timeout` passes (one call when
/// `timeout` is zero or less); `nil` if it never did.
func poll<T>(
  isolation: isolated (any Actor)? = #isolation, within timeout: Duration,
  every interval: Duration = .milliseconds(100), _ check: () async throws -> T?
) async throws -> T? {
  let deadline = ContinuousClock.now + timeout
  while true {
    if let value = try await check() { return value }
    guard ContinuousClock.now < deadline else { return nil }
    try await Task.sleep(for: interval)
  }
}

/// Whether `condition` holds within `timeout`, checked every `interval`.
func waitUntil(
  isolation: isolated (any Actor)? = #isolation, within timeout: Duration,
  every interval: Duration = .milliseconds(100), _ condition: () async throws -> Bool
) async throws -> Bool {
  try await poll(within: timeout, every: interval) { try await condition() ? () : nil } != nil
}
