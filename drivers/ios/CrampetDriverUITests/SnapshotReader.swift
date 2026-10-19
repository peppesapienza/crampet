import CrampetDriver
import CrampetPrimitives
import XCTest

@MainActor
struct SnapshotReader {
  static let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

  func snapshot(_ payload: SnapshotPayload) throws(DriverError) -> RawSnapshot {
    let clock = ContinuousClock()
    let start = clock.now
    let app = try XCUIApplication.foreground(payload.appId)

    let root: any XCUIElementSnapshot
    do {
      root = try app.snapshot()
    } catch {
      throw DriverError(code: .internal, message: "snapshot() failed: \(error)")
    }

    var system: [RawSnapshot.Node] = []
    if payload.includeSystemSurfaces {
      let alerts = Self.springboard.alerts
      for index in 0..<alerts.count {
        if let alert = try? alerts.element(boundBy: index).snapshot() {
          system.append(RawSnapshot.Node(alert, maxDepth: payload.maxDepth))
        }
      }
    }

    return RawSnapshot(
      app: RawSnapshot.Node(root, maxDepth: payload.maxDepth),
      system: system,
      screen: Size(width: root.frame.width, height: root.frame.height),
      orientation: RawSnapshot.Orientation(XCUIDevice.shared.orientation),
      durationMs: (clock.now - start).milliseconds
    )
  }
}

extension RawSnapshot.Node {
  @MainActor
  init(_ snapshot: some XCUIElementSnapshot, maxDepth: Int?, depth: Int = 0) {
    let children =
      if let maxDepth, depth >= maxDepth {
        [RawSnapshot.Node]()
      } else {
        snapshot.children.map { RawSnapshot.Node($0, maxDepth: maxDepth, depth: depth + 1) }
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
      hasFocus: snapshot.hasKeyboardFocus,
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

@MainActor
extension XCUIElementSnapshot {
  /// `hasFocus` is the tvOS focus engine's, never set for an iOS field, and
  /// `dictionaryRepresentation` doesn't carry keyboard focus (#130). The snapshot object has the
  /// undocumented `hasKeyboardFocus` attribute, as `XCUIElement` does: only read (D4), and free,
  /// where a `hasKeyboardFocus == true` query costs 10–100 ms per snapshot (measured, iOS 27).
  fileprivate var hasKeyboardFocus: Bool {
    guard let object = self as? NSObject,
      object.responds(to: NSSelectorFromString("hasKeyboardFocus"))
    else { return false }
    return object.value(forKey: "hasKeyboardFocus") as? Bool == true
  }
}

extension Rect {
  init(_ rect: CGRect) {
    self.init(x: rect.minX, y: rect.minY, width: rect.width, height: rect.height)
  }
}

extension RawSnapshot.Orientation {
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
