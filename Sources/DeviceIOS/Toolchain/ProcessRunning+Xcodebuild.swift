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
    let output: ProcessOutput
    do {
      output = try await run(.xcrun(["xcodebuild"] + arguments), timeout: timeout, check: check)
    } catch let error as CrampetError
      where error.code == .processFailed && error.message.isMissingXcode
    {
      throw CrampetError.toolchainMissing(error.message)
    }
    if !output.succeeded, output.failure.message.isMissingXcode {
      throw CrampetError.toolchainMissing(output.failure.message)
    }
    return output
  }
}

extension ProcessOutput {
  /// `BUILD_FAILED` for a failed `xcodebuild` build of `subject`, its whole output kept in `log`
  /// (the hint says where).
  func buildFailed(_ subject: String, log: URL) -> CrampetError {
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
