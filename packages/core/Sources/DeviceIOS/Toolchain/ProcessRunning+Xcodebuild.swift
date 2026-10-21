import CrampetPrimitives
import CrampetProcesses
import Foundation

extension ProcessRunning {
  /// Runs `xcrun xcodebuild <arguments>`, the one way DeviceIOS calls it.
  ///
  /// - Throws: `TOOLCHAIN_MISSING` when there's no usable Xcode (only the Command Line Tools, or
  ///   none), whatever `check` says; otherwise what `run` throws.
  func xcodebuild(_ arguments: [String], timeout: Duration?, check: Bool = true) async throws
    -> ProcessOutput
  {
    let output = try await run(
      .xcrun(["xcodebuild"] + arguments), timeout: timeout, check: false)
    if !output.succeeded {
      if output.failure.message.isMissingXcode {
        throw CrampetError.toolchainMissing(output.failure.message)
      }
      if check { throw output.failure }
    }
    return output
  }
}

extension ProcessOutput {
  /// Writes the whole output of a failed `xcodebuild` build of `subject` to `log`, and returns
  /// `BUILD_FAILED` with the log's path in the hint.
  func buildFailure(_ subject: String, writingLogTo log: URL) -> CrampetError {
    try? (stdout + stderr).write(to: log)
    return CrampetError(
      code: .buildFailed, message: "Building \(subject) failed: \(failure.message)",
      hint: "Full log: \(log.path(percentEncoded: false))")
  }
}

extension String {
  /// Whether a failed `xcrun xcodebuild` says there's no usable Xcode.
  fileprivate var isMissingXcode: Bool {
    contains("requires Xcode") || contains("unable to find utility")
      || contains("active developer directory")
  }
}
