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
