//
//  ElementTypeNames.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

/// Maps `XCUIElement.ElementType` to the wire's `ElementType` (`RawSnapshot.Node.elementType`,
/// `ElementQuery.elementType`). The wire type is qualified as `CrampetDriver.ElementType` so it
/// can't be confused with `XCUIElement.ElementType` inside this extension.
extension XCUIElement.ElementType {
  /// Reverse of `wireType`, derived from it so there's one list. Raw values without a known case
  /// come back as the `type<rawValue>` fallback and are skipped.
  private static let byWireType: [CrampetDriver.ElementType: XCUIElement.ElementType] = {
    var types: [CrampetDriver.ElementType: XCUIElement.ElementType] = [:]
    for raw in UInt(0)...255 {
      guard let type = XCUIElement.ElementType(rawValue: raw), !type.isUnmapped else { continue }
      types[type.wireType] = type
    }
    return types
  }()

  /// The wire value for this type; types newer than this switch fall back to `type<rawValue>`.
  /// A switch rather than a table so the compiler warns ("switch must be exhaustive") when a new
  /// SDK adds a case. Only a warning: `@unknown default` downgrades it, and Swift 6.4's
  /// `-warnings-as-errors` doesn't escalate it (checked 2026-09-30), so watch the build log.
  var wireType: CrampetDriver.ElementType {
    switch self {
    case .any: .any
    case .other: .other
    case .application: .application
    case .group: .group
    case .window: .window
    case .sheet: .sheet
    case .drawer: .drawer
    case .alert: .alert
    case .dialog: .dialog
    case .button: .button
    case .radioButton: .radioButton
    case .radioGroup: .radioGroup
    case .checkBox: .checkBox
    case .disclosureTriangle: .disclosureTriangle
    case .popUpButton: .popUpButton
    case .comboBox: .comboBox
    case .menuButton: .menuButton
    case .toolbarButton: .toolbarButton
    case .popover: .popover
    case .keyboard: .keyboard
    case .key: .key
    case .navigationBar: .navigationBar
    case .tabBar: .tabBar
    case .tabGroup: .tabGroup
    case .toolbar: .toolbar
    case .statusBar: .statusBar
    case .table: .table
    case .tableRow: .tableRow
    case .tableColumn: .tableColumn
    case .outline: .outline
    case .outlineRow: .outlineRow
    case .browser: .browser
    case .collectionView: .collectionView
    case .slider: .slider
    case .pageIndicator: .pageIndicator
    case .progressIndicator: .progressIndicator
    case .activityIndicator: .activityIndicator
    case .segmentedControl: .segmentedControl
    case .picker: .picker
    case .pickerWheel: .pickerWheel
    case .switch: .switch
    case .toggle: .toggle
    case .link: .link
    case .image: .image
    case .icon: .icon
    case .searchField: .searchField
    case .scrollView: .scrollView
    case .scrollBar: .scrollBar
    case .staticText: .staticText
    case .textField: .textField
    case .secureTextField: .secureTextField
    case .datePicker: .datePicker
    case .textView: .textView
    case .menu: .menu
    case .menuItem: .menuItem
    case .menuBar: .menuBar
    case .menuBarItem: .menuBarItem
    case .map: .map
    case .webView: .webView
    case .incrementArrow: .incrementArrow
    case .decrementArrow: .decrementArrow
    case .timeline: .timeline
    case .ratingIndicator: .ratingIndicator
    case .valueIndicator: .valueIndicator
    case .splitGroup: .splitGroup
    case .splitter: .splitter
    case .relevanceIndicator: .relevanceIndicator
    case .colorWell: .colorWell
    case .helpTag: .helpTag
    case .matte: .matte
    case .dockItem: .dockItem
    case .ruler: .ruler
    case .rulerMarker: .rulerMarker
    case .grid: .grid
    case .levelIndicator: .levelIndicator
    case .cell: .cell
    case .layoutArea: .layoutArea
    case .layoutItem: .layoutItem
    case .handle: .handle
    case .stepper: .stepper
    case .tab: .tab
    case .touchBar: .touchBar
    case .statusItem: .statusItem
    @unknown default: CrampetDriver.ElementType(rawValue: "type\(rawValue)")
    }
  }

  /// True when `wireType` is the `type<rawValue>` fallback, i.e. this driver has no name for it.
  var isUnmapped: Bool { wireType.rawValue == "type\(rawValue)" }

  /// Nil for values this driver doesn't know (e.g. another platform's class name).
  init?(wireType: CrampetDriver.ElementType) {
    guard let type = Self.byWireType[wireType] else { return nil }
    self = type
  }
}
