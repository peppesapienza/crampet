//
//  SnapshotReader.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

@MainActor
struct SnapshotReader {
  static let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

  func snapshot(_ payload: SnapshotPayload) throws(DriverError) -> RawSnapshot {
    let clock = ContinuousClock()
    let start = clock.now
    let app = XCUIApplication(bundleIdentifier: payload.appId)
    guard app.state == .runningForeground else {
      throw DriverError(code: .appNotRunning, message: "\(payload.appId) is not in the foreground")
    }

    let root: any XCUIElementSnapshot
    do {
      root = try app.snapshot()
    } catch {
      throw DriverError(code: .internal, message: "snapshot() failed: \(error)")
    }

    var system: [RawNode] = []
    if payload.includeSystemSurfaces {
      let alerts = Self.springboard.alerts
      for index in 0..<alerts.count {
        if let alert = try? alerts.element(boundBy: index).snapshot() {
          system.append(RawNode(alert, maxDepth: payload.maxDepth))
        }
      }
    }

    return RawSnapshot(
      app: RawNode(root, maxDepth: payload.maxDepth),
      system: system,
      screen: Size(width: root.frame.width, height: root.frame.height),
      orientation: Orientation(XCUIDevice.shared.orientation),
      durationMs: (clock.now - start).milliseconds
    )
  }
}

extension RawNode {
  @MainActor
  init(_ snapshot: some XCUIElementSnapshot, maxDepth: Int?, depth: Int = 0) {
    let children =
      if let maxDepth, depth >= maxDepth {
        [RawNode]()
      } else {
        snapshot.children.map { RawNode($0, maxDepth: maxDepth, depth: depth + 1) }
      }
    self.init(
      elementType: snapshot.elementType.wireType,
      identifier: snapshot.identifier.nilIfEmpty,
      label: snapshot.label.nilIfEmpty,
      title: snapshot.title.nilIfEmpty,
      value: Self.string(from: snapshot.value),
      placeholder: snapshot.placeholderValue?.nilIfEmpty,
      frame: Rect(snapshot.frame),
      isEnabled: snapshot.isEnabled,
      isSelected: snapshot.isSelected,
      hasFocus: snapshot.hasFocus,
      children: children
    )
  }

  private static func string(from value: Any?) -> String? {
    switch value {
    case let string as String: string.nilIfEmpty
    case let number as NSNumber: number.stringValue
    default: nil
    }
  }
}

extension Rect {
  init(_ rect: CGRect) {
    self.init(x: rect.minX, y: rect.minY, width: rect.width, height: rect.height)
  }
}

extension Orientation {
  init(_ orientation: UIDeviceOrientation) {
    self =
      switch orientation {
      case .portraitUpsideDown: .portraitUpsideDown
      case .landscapeLeft: .landscapeLeft
      case .landscapeRight: .landscapeRight
      default: .portrait
      }
  }
}

extension String {
  var nilIfEmpty: String? { isEmpty ? nil : self }
}

extension Duration {
  var milliseconds: Int {
    Int(components.seconds * 1000 + components.attoseconds / 1_000_000_000_000_000)
  }
}
