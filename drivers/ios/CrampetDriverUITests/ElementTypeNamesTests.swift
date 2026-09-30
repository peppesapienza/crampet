//
//  ElementTypeNamesTests.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

/// Checks the `XCUIElement.ElementType` ↔ wire `ElementType` mapping. Needs no app or driver env.
final class ElementTypeNamesTests: XCTestCase {
  /// Every raw value the switch names (the ObjC enum is contiguous, so 0...255 is plenty).
  private let mapped: [XCUIElement.ElementType] = (UInt(0)...255).compactMap {
    guard let type = XCUIElement.ElementType(rawValue: $0), !type.isUnmapped else { return nil }
    return type
  }

  func testMappedTypesRoundTrip() {
    for type in mapped {
      XCTAssertEqual(
        XCUIElement.ElementType(wireType: type.wireType), type, "\(type.wireType)")
    }
  }

  func testWireNamesAreUnique() {
    XCTAssertEqual(Set(mapped.map(\.wireType)).count, mapped.count)
  }

  /// `CrampetDriver.ElementType` declares 83 iOS constants; keep them in step with the switch.
  func testCoversTheIOSVocabulary() {
    XCTAssertEqual(mapped.count, 83)
    XCTAssertEqual(XCUIElement.ElementType.button.wireType, .button)
    XCTAssertEqual(XCUIElement.ElementType.staticText.wireType, .staticText)
    XCTAssertEqual(XCUIElement.ElementType.secureTextField.wireType, .secureTextField)
    XCTAssertEqual(XCUIElement.ElementType.switch.wireType, .switch)
    XCTAssertEqual(XCUIElement.ElementType(wireType: .button), .button)
  }

  func testUnknownWireTypesAreRejected() {
    XCTAssertNil(XCUIElement.ElementType(wireType: "android.widget.Button"))
    XCTAssertNil(XCUIElement.ElementType(wireType: "type999"))
    XCTAssertEqual(XCUIElement.ElementType(rawValue: 999)?.wireType, "type999")
  }
}
