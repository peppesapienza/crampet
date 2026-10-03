import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation

/// The `UIDriver` port on CrampetDriver: translates the Device context's queries and actions into
/// the driver's wire types and sends them through `DriverClient`.
public struct XCUITestUIDriver: UIDriver {
  public let client: DriverClient

  public init(client: DriverClient) {
    self.client = client
  }

  public func snapshot(of appID: String, generation: Int, firstRef: Int) async throws -> Snapshot {
    try await client.snapshot(of: appID, generation: generation, firstRef: firstRef)
  }

  public func act(
    _ action: CrampetDevice.ElementAction, on target: ElementTarget, in appID: String,
    timeout: Duration
  ) async throws -> ActionOutcome {
    let payload = ActPayload(
      appId: appID, target: try ActTarget(target), action: CrampetDriver.ElementAction(action),
      timeoutMs: timeout.milliseconds)
    // The HTTP timeout leaves room for the driver's own wait, scrolling and the fallback.
    let result = try await client.send(.act, payload, timeout: timeout + .seconds(30))
    return ActionOutcome(result)
  }

  public func hideKeyboard(in appID: String) async throws {
    _ = try await client.send(.hideKeyboard, AppPayload(appId: appID))
  }
}

extension ActTarget {
  fileprivate init(_ target: ElementTarget) throws {
    switch target {
    case .element(let query, let expectedFrame):
      self = .element(query: try CrampetDriver.ElementQuery(query), expectedFrame: expectedFrame)
    case .point(let point):
      self = .point(x: point.x, y: point.y)
    }
  }
}

extension CrampetDriver.ElementQuery {
  /// The wire query for a Device query: the same keys, with `nativeType` as the element type.
  fileprivate init(_ query: CrampetDevice.ElementQuery) throws {
    guard
      let wire = CrampetDriver.ElementQuery(
        elementType: query.nativeType.map(ElementType.init(rawValue:)),
        identifier: query.identifier, label: query.label, text: query.text, index: query.index)
    else {
      throw CrampetError(code: .invalidArguments, message: "\(query) has no identity key")
    }
    self = wire
  }
}

extension CrampetDriver.ElementAction {
  fileprivate init(_ action: CrampetDevice.ElementAction) {
    self =
      switch action {
      case .tap: .tap
      case .doubleTap: .doubleTap
      case .longPress(let duration): .longPress(durationMs: duration.milliseconds)
      case .typeText(let text, let replace): .typeText(text: text, replace: replace)
      case .clear: .clear
      case .scrollIntoView: .scrollIntoView
      }
  }
}

extension ActionOutcome {
  fileprivate init(_ result: ActResult) {
    let method: Method =
      switch result.method {
      case .element: .element
      case .coordinateAtResolvedFrame: .coordinateAtResolvedFrame
      case .point: .point
      }
    self.init(method: method, resolvedFrame: result.resolvedFrame, matches: result.matches)
  }
}

extension Duration {
  fileprivate var milliseconds: Int {
    Int(components.seconds) * 1000 + Int(components.attoseconds / 1_000_000_000_000_000)
  }
}
