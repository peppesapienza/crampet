import Foundation

enum Architecture: String, Sendable {
  case arm64
  case x8664 = "x86_64"

  /// What this Mac's simulators run, also when Crampet is an `x86_64` process under Rosetta.
  static let host = Architecture(arm64Hardware: Self.hasArm64Hardware)

  init(arm64Hardware: Bool) {
    self = arm64Hardware ? .arm64 : .x8664
  }

  /// `hw.optional.arm64` is the hardware, so 1 under Rosetta too (`#if arch` is how Crampet was
  /// compiled); it doesn't exist on an Intel Mac.
  private static var hasArm64Hardware: Bool {
    var value: Int32 = 0
    var size = MemoryLayout<Int32>.size
    return sysctlbyname("hw.optional.arm64", &value, &size, nil, 0) == 0 && value == 1
  }
}
