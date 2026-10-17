import CrampetDevice
import CrampetExecution
import CrampetPrimitives
import CrampetProjects

// `crampet.yaml`'s sections, mapped to the types of the contexts that use them. Projects keeps
// them as plain settings so it doesn't depend on those contexts (docs/03-domain-model.md, Projects).

extension Runner.Configuration {
  /// The runner's inputs from the project's config: the default timeout (D14), the project's
  /// interruptions (D15) and when to take screenshots (D26).
  init(_ config: ProjectConfig) {
    self.init(
      defaultTimeout: config.defaults.timeout,
      interruptions: config.interruptions.map(Interruption.init),
      screenshots: Screenshots(config.evidence.screenshots))
  }
}

extension Runner.Configuration.Screenshots {
  init(_ screenshots: ProjectConfig.Evidence.Screenshots) {
    self =
      switch screenshots {
      case .divergence: .divergence
      case .everyStep: .everyStep
      }
  }
}

extension Interruption {
  init(_ interruption: ProjectConfig.Interruption) {
    self.init(title: interruption.title, buttons: interruption.buttons, press: interruption.press)
  }
}

extension DeviceSpec {
  /// The iOS device the config pins, in the config's locale (D29); `nil` when it names no model.
  ///
  /// - Throws: `CONFIG_INVALID` when the locale or the runtime isn't one.
  init?(iOS device: ProjectConfig.Device) throws {
    guard let ios = device.ios else { return nil }
    let locale = try DeviceLocale(device)
    let osVersion = try ios.runtime.map { runtime in
      guard let version = OSVersion(runtime) else {
        throw CrampetError(
          code: .configInvalid, message: "crampet.yaml: `\(runtime)` isn't an OS version",
          hint: "Set device.ios.runtime to a version such as 27 or 27.0")
      }
      return version
    }
    self.init(name: ios.model, osVersion: osVersion, locale: locale)
  }
}

extension ProjectConfig.IOSDevice {
  /// What `crampet init` pins for `device` (D49): its model and its OS version.
  init(pinning device: DeviceInfo) {
    self.init(model: device.name, runtime: device.osVersion.description)
  }
}

extension DeviceLocale {
  /// The locale the config pins devices to (D29).
  ///
  /// - Throws: `CONFIG_INVALID` when it isn't one.
  init(_ device: ProjectConfig.Device) throws {
    guard let locale = DeviceLocale(rawValue: device.locale) else {
      throw CrampetError(
        code: .configInvalid, message: "crampet.yaml: `\(device.locale)` isn't a locale",
        hint: "Set device.locale to a locale identifier such as en_US or de_DE")
    }
    self = locale
  }
}
