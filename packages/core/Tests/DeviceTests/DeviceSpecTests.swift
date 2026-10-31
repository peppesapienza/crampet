import CrampetDevice
import Testing

struct DeviceSpecTests {
  static func device(
    _ id: String, name: String = "iPhone 17", os: String = "27.0",
    _ state: DeviceInfo.State = .shutdown, available: Bool = true
  ) -> DeviceInfo {
    DeviceInfo(
      id: DeviceID(id), name: name, osName: "iOS", osVersion: OSVersion(os)!, state: state,
      isAvailable: available)
  }

  @Test func prefersABootedDeviceOverANewerRuntime() {
    let devices = [
      Self.device("A", os: "27.0"),
      Self.device("B", os: "26.5", .booted),
    ]
    #expect(DeviceSpec(model: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
  }

  @Test func otherwisePicksTheNewestRuntime() {
    let devices = [
      Self.device("A", os: "26.5"),
      Self.device("B", os: "27.0"),
      Self.device("C", name: "iPhone 17 Pro", os: "27.1", .booted),
    ]
    #expect(DeviceSpec(model: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
  }

  @Test func honoursTheOSVersion() {
    let devices = [
      Self.device("A", os: "26.5"),
      Self.device("B", os: "27.0", .booted),
    ]
    let spec = DeviceSpec(model: "iPhone 17", osVersion: OSVersion("26"))
    #expect(spec.select(from: devices)?.id == DeviceID("A"))
    #expect(
      DeviceSpec(model: "iPhone 17", osVersion: OSVersion("25")).select(from: devices) == nil)
  }

  @Test func matchesTheModelWhateverTheDevicesName() {
    let created = DeviceInfo(
      id: DeviceID("C"), name: "Crampet iPhone 18 (iOS 27.0)", model: "iPhone 18", osName: "iOS",
      osVersion: OSVersion([27, 0]), state: .shutdown)
    #expect(DeviceSpec(model: "iPhone 18").select(from: [created])?.id == DeviceID("C"))
    #expect(DeviceSpec(model: created.name).select(from: [created]) == nil)
  }

  @Test func skipsUnavailableDevices() {
    let devices = [
      Self.device("A", os: "28.0", .booted, available: false),
      Self.device("B", os: "27.0"),
    ]
    #expect(DeviceSpec(model: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
    #expect(DeviceSpec(id: DeviceID("A")).select(from: devices) == nil)
  }

  @Test func explicitIdWins() {
    let devices = [Self.device("A", .booted), Self.device("B")]
    #expect(DeviceSpec(id: DeviceID("B")).select(from: devices)?.id == DeviceID("B"))
    #expect(DeviceSpec(id: DeviceID("Z")).select(from: devices) == nil)
  }

  @Test func tiesGoToTheSmallestIdForAStableChoice() {
    let devices = [Self.device("B"), Self.device("A")]
    #expect(DeviceSpec(model: "iPhone 17").select(from: devices)?.id == DeviceID("A"))
  }

  @Test func describesItselfForMessages() {
    #expect(DeviceSpec(id: DeviceID("ABC")).description == "id ABC")
    #expect(DeviceSpec(model: "iPhone 17").description == #""iPhone 17""#)
    #expect(
      DeviceSpec(model: "iPhone 17", osVersion: OSVersion("26")).description
        == #""iPhone 17" on OS 26"#)
  }
}

struct DeviceLocaleTests {
  @Test func readsLanguageAndRegionIdentifiers() {
    #expect(DeviceLocale(rawValue: "en_US")?.languageTag == "en-US")
    #expect(DeviceLocale(rawValue: "de-DE")?.rawValue == "de_DE")
    #expect(DeviceLocale(rawValue: "zh_Hans_CN")?.languageTag == "zh-Hans-CN")
    #expect(DeviceLocale(rawValue: "es_419") != nil)
    #expect(DeviceLocale(rawValue: "it") != nil)
    for invalid in ["", "EN_us", "english", "en_", "_US", "en US"] {
      #expect(DeviceLocale(rawValue: invalid) == nil, "\(invalid)")
    }
  }
}
