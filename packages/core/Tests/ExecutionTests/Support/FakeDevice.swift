import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization

struct FakeElement: Sendable {
  var role: Role
  var identifier: String?
  var label: String?
  var text: String?
  var next: String?
  /// A prompt the first tap shows instead of doing anything else, as if the prompt swallowed it.
  var prompt: DeviceAlert?
  /// Whether the driver refuses the first tap as covered (`TARGET_NOT_HITTABLE`).
  var refusesOnce = false
  var crashes = false
  /// Scrolls with its screen's list: placed by its position in the list, not stacked.
  var inList = false
  /// Slides 10 points further down with each snapshot asked for, until this many have been, as a
  /// view that is still settling after a transition.
  var movesUntilSnapshot = 0
  /// Missing from every snapshot before this one (counting them all), as an element of the next
  /// screen that isn't in yet mid-transition.
  var appearsAtSnapshot = 0
  /// Missing from this snapshot on, as an element of the outgoing screen.
  var goneAtSnapshot = Int.max

  static func button(_ label: String, id: String? = nil, next: String? = nil) -> Self {
    FakeElement(role: .button, identifier: id, label: label, next: next)
  }

  static func field(_ id: String, secure: Bool = false) -> Self {
    FakeElement(role: secure ? .secureTextField : .textField, identifier: id)
  }

  static func text(_ text: String, id: String? = nil) -> Self {
    FakeElement(role: .staticText, identifier: id, label: text, text: text)
  }

  static func row(_ text: String) -> Self {
    FakeElement(role: .staticText, label: text, text: text, inList: true)
  }
}

/// A fake app on a fake 400×800 device, as both its `UIDriver` and its `DeviceLifecycle`: named
/// screens of elements stacked 60 points apart, taps that move between screens or show prompts,
/// fields that keep what's typed, a list that scrolls 300 points a swipe, and a log of every call
/// that changes something.
final class FakeDevice: UIDriver, DeviceLifecycle {
  struct Recording: DeviceRecording {
    let file: URL
    func stop() async throws {}
  }

  private struct State {
    var screen: String
    var appState = AppState.foreground
    var values: [String: String] = [:]
    var prompt: DeviceAlert?
    var scrollOffset = 0.0
    var crashed: CrashReport?
    /// The field with keyboard focus: the last one typed into.
    var focused: String?
    /// Elements (by label) whose one-off prompt or refusal has happened.
    var spent: Set<String> = []
    var log: [String] = []
    /// How many snapshots were asked for; the fake's own look at the screen in `act` isn't one.
    var snapshots = 0
    /// The frame each tap expected its element to have.
    var tappedFrames: [Rect] = []

    /// Whether the system prompts that can be prevented are (`prepare`).
    var preventsPrompts = false

    mutating func enter(
      _ screen: String, prompts: [String: DeviceAlert], preventable: [String: DeviceAlert]
    ) {
      self.screen = screen
      scrollOffset = 0
      focused = nil
      if let prompt = prompts[screen] { self.prompt = prompt }
      if !preventsPrompts, let prompt = preventable[screen] { self.prompt = prompt }
    }
  }

  private let screens: [String: [FakeElement]]
  /// Prompts that show when their screen is reached.
  private let prompts: [String: DeviceAlert]
  /// Prompts that show when their screen is reached unless system prompts are prevented.
  private let preventable: [String: DeviceAlert]
  private let state: Mutex<State>
  /// How long each snapshot takes, as a real one does (50–110 ms on iOS).
  private let snapshotTakes: Duration
  private static let screenSize = Size(width: 400, height: 800)

  init(
    screens: [String: [FakeElement]], start: String, prompts: [String: DeviceAlert] = [:],
    preventable: [String: DeviceAlert] = [:],
    appState: AppState = .foreground, snapshotTakes: Duration = .zero
  ) {
    self.snapshotTakes = snapshotTakes
    self.screens = screens
    self.prompts = prompts
    self.preventable = preventable
    state = Mutex(State(screen: start, appState: appState))
  }

  var log: [String] { state.withLock { $0.log } }
  var screen: String { state.withLock { $0.screen } }
  var snapshots: Int { state.withLock { $0.snapshots } }
  var tappedFrames: [Rect] { state.withLock { $0.tappedFrames } }
  func value(of identifier: String) -> String? { state.withLock { $0.values[identifier] } }

  // MARK: UIDriver

  func health() async throws -> UIDriverHealth {
    UIDriverHealth(
      driverVersion: "fake", osVersion: "27.0", deviceName: "Fake", uptime: .seconds(1))
  }

  func appState(of appID: String) async throws -> AppState { state.withLock { $0.appState } }

  func activate(_ appID: String) async throws -> AppState { .foreground }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    if snapshotTakes > .zero { try await Task.sleep(for: snapshotTakes) }
    state.withLock { $0.snapshots += 1 }
    return try shown(of: appID, generation: generation, system: includingSystemSurfaces)
  }

  private func shown(of appID: String, generation: Int, system includesSystem: Bool = true) throws
    -> Snapshot
  {
    try state.withLock { state in
      guard state.appState == .foreground else {
        throw CrampetError(code: .appNotRunning, message: "The app isn't running")
      }
      var number = 1
      func ref() -> ElementRef {
        number += 1
        return ElementRef(number)
      }
      var stacked = 0.0
      var listed = 0.0
      let shown = (screens[state.screen] ?? []).filter {
        ($0.appearsAtSnapshot..<$0.goneAtSnapshot).contains(state.snapshots)
      }
      let nodes = shown.map { element in
        let y: Double
        if element.inList {
          y = 100 + listed * 60 - state.scrollOffset
          listed += 1
        } else {
          y = 100 + stacked * 60 + 10 * Double(min(state.snapshots, element.movesUntilSnapshot))
          stacked += 1
        }
        return ElementNode(
          ref: ref(), role: element.role, nativeType: element.role.rawValue,
          identifier: element.identifier, label: element.label, text: element.text,
          value: element.identifier.flatMap { state.values[$0] },
          frame: Rect(x: 0, y: y, width: 400, height: 44),
          traits: element.identifier != nil && element.identifier == state.focused
            ? [.enabled, .focused] : .enabled)
      }
      let system = state.prompt.map { prompt in
        [
          ElementNode(
            ref: ref(), role: .alert, nativeType: "alert", label: prompt.title,
            frame: Rect(x: 50, y: 300, width: 300, height: 200),
            children: prompt.buttons.map {
              ElementNode(
                ref: ref(), role: .button, nativeType: "button", label: $0,
                frame: Rect(x: 60, y: 450, width: 280, height: 40))
            })
        ]
      }
      return Snapshot(
        generation: generation, appID: appID,
        root: ElementNode(
          ref: ElementRef(1), role: .application, nativeType: "application",
          frame: Rect(size: Self.screenSize), children: nodes),
        system: includesSystem ? system ?? [] : [], screen: Self.screenSize,
        takenAt: .now)
    }
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    let snapshot = try shown(of: appID, generation: 0)
    return try state.withLock { state in
      guard case .element(let query, let expected) = target else {
        state.log.append("\(action) \(target)")
        return ActionOutcome(method: .point, resolvedFrame: nil, matches: 1)
      }
      let matches = snapshot.root.children.filter(query.matches)
      guard matches.count == 1, let node = matches.first,
        let element = screens[state.screen]?.first(where: {
          $0.identifier == node.identifier && $0.label == node.label
        })
      else {
        throw CrampetError(code: .targetNotFound, message: "No \(query)")
      }
      switch action {
      case .tap:
        let key = element.label ?? element.identifier ?? ""
        if element.refusesOnce, state.spent.insert(key).inserted {
          state.log.append("refuse \(query)")
          throw CrampetError(code: .targetNotHittable, message: "Covered")
        }
        state.log.append("tap \(query)")
        if let expected { state.tappedFrames.append(expected) }
        if let prompt = element.prompt, state.spent.insert(key).inserted {
          state.prompt = prompt
          return ActionOutcome(method: .element, resolvedFrame: node.frame, matches: 1)
        }
        if element.crashes {
          state.appState = .notRunning
          state.crashed = CrashReport(
            file: URL(filePath: "/tmp/fake.ips"), appID: appID, date: .now,
            exception: "EXC_BREAKPOINT (SIGTRAP)", reason: "Trace/BPT trap: 5", frames: [])
        }
        if let next = element.next {
          state.enter(next, prompts: prompts, preventable: preventable)
        }
      case .typeText(let text, let replace):
        state.log.append("type \(replace ? "replacing" : "appending") into \(query)")
        let key = element.identifier ?? ""
        state.values[key] = (replace ? "" : state.values[key] ?? "") + text
        state.focused = key
      default:
        state.log.append("\(action) \(query)")
      }
      return ActionOutcome(method: .element, resolvedFrame: node.frame, matches: 1)
    }
  }

  func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    state.withLock { state in
      state.log.append("swipe")
      let listLength = Double(screens[state.screen]?.filter(\.inList).count ?? 0) * 60
      let limit = max(listLength + 100 - Self.screenSize.height, 0)
      state.scrollOffset = min(max(state.scrollOffset + (start.y - end.y), 0), limit)
    }
  }

  func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert? {
    state.withLock { $0.prompt }
  }

  func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration) async throws
    -> DeviceAlert
  {
    try state.withLock { state in
      guard let prompt = state.prompt else {
        throw CrampetError(code: .alertNotFound, message: "No prompt")
      }
      state.log.append("answer \"\(prompt.title ?? "")\" with \(action)")
      state.prompt = nil
      return prompt
    }
  }

  func pressButton(_ button: DeviceButton) async throws {}

  func hideKeyboard(in appID: String) async throws {
    state.withLock { $0.log.append("hide keyboard") }
  }

  // MARK: DeviceLifecycle

  func list() async throws -> [DeviceInfo] { [] }
  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo {
    DeviceInfo(
      id: DeviceID("fake"), name: "Fake", osName: "iOS", osVersion: OSVersion([27]),
      state: .booted)
  }
  func deleteCreated() async throws -> [DeviceInfo] { [] }
  func shutdown(_ id: DeviceID) async throws {}

  func install(_ artifact: URL, on id: DeviceID) async throws {
    state.withLock { $0.log.append("install \(artifact.lastPathComponent)") }
  }

  func uninstall(_ appID: String, on id: DeviceID) async throws {
    state.withLock { state in
      state.log.append("uninstall")
      state.values = [:]
    }
  }

  func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws {
    state.withLock { state in
      let env = environment.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }
      state.log.append(
        "launch \(arguments.joined(separator: " "))\(env.isEmpty ? "" : " env \(env)")")
      state.appState = .foreground
      state.prompt = nil
      state.scrollOffset = 0
      if screens["welcome"] != nil { state.screen = "welcome" }
    }
  }

  func terminate(_ appID: String, on id: DeviceID) async throws {}
  func openURL(_ url: URL, on id: DeviceID) async throws {}

  func screenshot(on id: DeviceID) async throws -> Data {
    state.withLock { $0.log.append("screenshot") }
    return Data("png".utf8)
  }

  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws {
    guard let prevents = settings.preventsSystemPrompts else { return }
    state.withLock { state in
      state.preventsPrompts = prevents
      state.log.append(prevents ? "prevent system prompts" : "show system prompts")
    }
  }

  func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws {
    self.state.withLock { $0.log.append("permission \(permission.rawValue) \(state)") }
  }

  func startVideo(on id: DeviceID, to file: URL) async throws -> Recording { Recording(file: file) }
  func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine] { [] }

  func crashReports(appID: String, on id: DeviceID, since: Date) async throws -> [CrashReport] {
    state.withLock { $0.crashed.map { [$0] } ?? [] }
  }

  func crashReport(appID: String, on id: DeviceID, since: Date) async throws -> CrashReport? {
    state.withLock { $0.crashed }
  }
}
