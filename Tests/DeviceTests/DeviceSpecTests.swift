import CrampetDevice
import Foundation
import Testing

struct OSVersionTests {
  @Test func parsesAndPrints() {
    #expect(OSVersion("27.0")?.components == [27, 0])
    #expect(OSVersion("26.5.1")?.description == "26.5.1")
    #expect(OSVersion("27") == OSVersion([27, 0]), "missing components are zero")
    for invalid in ["", "27.", "iOS 27", "27.x", "-1"] {
      #expect(OSVersion(invalid) == nil, "\(invalid)")
    }
  }

  @Test func ordersNumerically() throws {
    let versions = ["26.5", "27.0", "18.1", "9.3", "27.0.1"].compactMap(OSVersion.init)
    #expect(versions.sorted().map(\.description) == ["9.3", "18.1", "26.5", "27.0", "27.0.1"])
    #expect(Set([OSVersion("27")!, OSVersion("27.0")!]).count == 1)
  }

  @Test func matchesOnlyTheRequestedComponents() throws {
    let v271 = try #require(OSVersion("27.1"))
    let v27 = try #require(OSVersion("27"))
    let v2701 = try #require(OSVersion("27.0.1"))
    #expect(v271.matches(v27))
    #expect(v27.matches(OSVersion("27.0")!))
    #expect(v2701.matches(OSVersion("27.0")!))
    #expect(!v271.matches(OSVersion("27.0")!))
    #expect(!v27.matches(OSVersion("26")!))
  }

  @Test func codesAsAString() throws {
    let data = try JSONEncoder().encode(OSVersion("27.0"))
    #expect(String(decoding: data, as: UTF8.self) == #""27.0""#)
    #expect(try JSONDecoder().decode(OSVersion.self, from: data) == OSVersion("27.0"))
  }
}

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
    #expect(DeviceSpec(name: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
  }

  @Test func otherwisePicksTheNewestRuntime() {
    let devices = [
      Self.device("A", os: "26.5"),
      Self.device("B", os: "27.0"),
      Self.device("C", name: "iPhone 17 Pro", os: "27.1", .booted),
    ]
    #expect(DeviceSpec(name: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
  }

  @Test func honoursTheOSVersion() {
    let devices = [
      Self.device("A", os: "26.5"),
      Self.device("B", os: "27.0", .booted),
    ]
    let spec = DeviceSpec(name: "iPhone 17", osVersion: OSVersion("26"))
    #expect(spec.select(from: devices)?.id == DeviceID("A"))
    #expect(
      DeviceSpec(name: "iPhone 17", osVersion: OSVersion("25")).select(from: devices) == nil)
  }

  @Test func skipsUnavailableDevices() {
    let devices = [
      Self.device("A", os: "28.0", .booted, available: false),
      Self.device("B", os: "27.0"),
    ]
    #expect(DeviceSpec(name: "iPhone 17").select(from: devices)?.id == DeviceID("B"))
    #expect(DeviceSpec(id: DeviceID("A")).select(from: devices) == nil)
  }

  @Test func explicitIdWins() {
    let devices = [Self.device("A", .booted), Self.device("B")]
    #expect(DeviceSpec(id: DeviceID("B")).select(from: devices)?.id == DeviceID("B"))
    #expect(DeviceSpec(id: DeviceID("Z")).select(from: devices) == nil)
  }

  @Test func tiesGoToTheSmallestIdForAStableChoice() {
    let devices = [Self.device("B"), Self.device("A")]
    #expect(DeviceSpec(name: "iPhone 17").select(from: devices)?.id == DeviceID("A"))
  }

  @Test func describesItselfForMessages() {
    #expect(DeviceSpec(id: DeviceID("ABC")).description == "id ABC")
    #expect(DeviceSpec(name: "iPhone 17").description == #""iPhone 17""#)
    #expect(
      DeviceSpec(name: "iPhone 17", osVersion: OSVersion("26")).description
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
