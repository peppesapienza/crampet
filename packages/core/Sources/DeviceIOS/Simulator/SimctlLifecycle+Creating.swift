import CrampetDevice
import CrampetPrimitives
import Foundation

// The simulators Crampet creates when none of a project's model and OS exists (D66), and
// removing them again (`crampet doctor --clean`).

extension SimctlLifecycle {
  /// Creates a simulator of `model` on the newest installed iOS runtime that matches `osVersion`
  /// and can run it.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when no matching runtime is installed (Crampet doesn't download
  ///   one) or none of them runs the model.
  func create(_ model: String, osVersion: OSVersion?) async throws -> DeviceInfo {
    let runtimes = try SimctlRuntimeList(
      simctlList: try await simctl(["list", "-j", "runtimes"]).stdout
    )
    .runtimes.compactMap { listed -> (version: OSVersion, listed: SimctlRuntimeList.Runtime)? in
      guard let runtime = SimctlLifecycle.Runtime(identifier: listed.identifier),
        runtime.osName == "iOS", listed.isAvailable ?? false,
        osVersion.map(runtime.version.matches) ?? true
      else { return nil }
      // The identifier's version, as `list()` reads a device's: `version` can name a patch.
      return (runtime.version, listed)
    }
    .sorted { $0.version > $1.version }
    let os = osVersion.map { "iOS \($0)" } ?? "iOS"
    guard let newest = runtimes.first else {
      throw CrampetError(
        code: .deviceNotFound, message: "No \(os) simulator runtime is installed",
        hint: [DeviceInfo].installHint(osVersion))
    }
    for (version, runtime) in runtimes {
      guard let type = runtime.supportedDeviceTypes?.first(where: { $0.name == model }) else {
        continue
      }
      let name = DeviceInfo.createdName(model: model, osVersion: version)
      let output = try await simctl(["create", name, type.identifier, runtime.identifier])
      return DeviceInfo(
        id: DeviceID(output.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines)),
        name: name, model: model, osName: "iOS", osVersion: version, state: .shutdown)
    }
    throw CrampetError(
      code: .deviceNotFound, message: "Xcode has no \"\(model)\" simulator for \(os)",
      hint: "Models: "
        + (newest.listed.supportedDeviceTypes ?? []).map(\.name).joined(separator: ", "))
  }

  public func deleteCreated() async throws -> [DeviceInfo] {
    let created = try await list().filter(\.isCreated)
    for device in created {
      if device.state != .shutdown { try await shutdown(device.id) }
      try await simctl(["delete", device.id.rawValue])
    }
    return created
  }
}

extension DeviceInfo {
  /// `Crampet iPhone 18 (iOS 27.0)`: how `deleteCreated()` tells the simulators Crampet created
  /// from the user's own, and from others named `Crampet …`.
  fileprivate static func createdName(model: String, osVersion: OSVersion) -> String {
    "Crampet \(model) (iOS \(osVersion))"
  }

  fileprivate var isCreated: Bool { name == Self.createdName(model: model, osVersion: osVersion) }
}

/// The shape of `simctl list -j runtimes`.
private struct SimctlRuntimeList: SimctlListing {
  struct Runtime: Decodable {
    let identifier: String
    let isAvailable: Bool?
    let supportedDeviceTypes: [SimctlDeviceType]?
  }
  let runtimes: [Runtime]
}
