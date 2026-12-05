// Generates this folder's golden files from the Swift build (#278). Not compiled here: copy it into
// packages/core/Tests/ExecutionTests, run
// `swift test --package-path packages/core --filter GoldenGeneration`, then delete the copy.
@testable import CrampetExecution
import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

struct GoldenGeneration {
  /// The repo, from packages/core/Tests/ExecutionTests/GoldenGeneration.swift.
  static let root = URL(filePath: #filePath).deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent()
  static let golden = root.appending(path: "crates/execution/tests/golden")
  static let date = Date(timeIntervalSince1970: 1_764_930_000)

  static var encoder: JSONEncoder {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
    encoder.dateEncodingStrategy = .iso8601
    return encoder
  }

  static func json<T: Encodable>(_ value: T) -> String {
    String(decoding: try! encoder.encode(value), as: UTF8.self)
  }

  @Test func serde() throws {
    var lines: [String] = []
    func p<T: Encodable>(_ name: String, _ value: T) { lines.append(name + "\t" + Self.json(value)) }
    let button = ElementNode(
      ref: ElementRef(2), role: .button, nativeType: "button", identifier: "pay",
      label: "Pay", frame: Rect(x: 0, y: 100, width: 400, height: 44))
    let snapshot = Snapshot(
      generation: 3, appID: "dev.example.app",
      root: ElementNode(
        ref: ElementRef(1), role: .application, nativeType: "application",
        frame: Rect(x: 0, y: 0, width: 400, height: 800), children: [button]),
      system: [], screen: Size(width: 400, height: 800), takenAt: Self.date)
    let alert = DeviceAlert(title: "Enjoying the app?", message: "Tell us", buttons: ["Rate", "Later"])
    let error = CrampetError(code: .targetNotFound, message: "Nothing on screen matches { id: \"x\" } after 10.0 seconds", hint: "Look")
    p("stepPaths", [StepPath.preconditions, StepPath(rawValue: "s1"), StepPath(rawValue: "s1/s3")])
    p("stepStatuses", [StepResult.Status.passed, .failed, .skipped])
    p("warnings", [StepResult.Warning.selectorDrift(fallback: 1), .noEffect, .interruption(alert: alert, pressed: "Later")])
    p("stepPassed", StepResult(
      path: StepPath(rawValue: "s1/s2"), flowID: "auth.sign-in", status: .passed,
      duration: .milliseconds(1234), warnings: [.noEffect], error: nil, snapshot: snapshot,
      screenshot: Data("png".utf8)))
    p("stepSkipped", StepResult(
      path: StepPath(rawValue: "s1"), flowID: "t", status: .skipped, duration: .seconds(10),
      warnings: [], error: error, snapshot: nil, screenshot: nil))
    p("runStatuses", [RunResult.Status.passed, .failed, .error])
    let crash = CrashReport(
      file: URL(fileURLWithPath: "/tmp/Crash Logs/SampleApp.ips"), appID: "dev.example.app",
      date: Self.date, exception: "EXC_BREAKPOINT (SIGTRAP)", reason: "Trace/BPT trap: 5",
      frames: ["main (SampleApp)"])
    let divergence = Divergence(
      path: StepPath(rawValue: "s2"), flowID: "t", intent: "Home shows", error: error,
      snapshot: snapshot, screenshot: Data([0, 1, 2, 255]), appState: .notRunning, crash: crash)
    p("divergence", divergence)
    p("divergenceBare", Divergence(
      path: .preconditions, flowID: "t", intent: "Test", error: error, snapshot: nil,
      screenshot: nil, appState: nil, crash: nil))
    p("runPassed", RunResult(
      flowID: "t", status: .passed, duration: .milliseconds(2500), steps: [], divergence: nil))
    p("runFailed", RunResult(
      flowID: "t", status: .failed, duration: .nanoseconds(1_500_000_001),
      steps: [StepResult(
        path: StepPath(rawValue: "s2"), flowID: "t", status: .failed, duration: .milliseconds(10),
        warnings: [.selectorDrift(fallback: 0)], error: error, snapshot: nil, screenshot: nil)],
      divergence: divergence))
    p("runStatusesRun", [Run.Status.running, .completed, .error, .cancelled])
    p("triggers", [Run.Trigger.cli, .app, .ci])
    p("healModes", [Run.HealMode.off, .propose, .auto])
    let setup = Run.Setup(
      platform: .ios, deviceName: "Crampet iPhone 17 (iOS 27.0)", osName: "iOS",
      osVersion: OSVersion([27, 0]), locale: DeviceLocale(rawValue: "en_US")!, build: "abc123",
      revision: Run.Revision(commit: "e058f7e", isDirty: true), trigger: .cli,
      environment: "staging", healMode: .propose)
    p("setup", setup)
    p("setupBare", Run.Setup(
      platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([26, 1]),
      locale: DeviceLocale(rawValue: "de_DE")!, build: nil, revision: nil, trigger: .ci,
      environment: nil, healMode: .off))
    p("run", Run(
      id: RunID(rawValue: UUID(uuidString: "6F9619FF-8B86-D011-B42D-00C04FC964FF")!),
      projectID: "4E2B7A1C-0000-4000-8000-000000000001",
      sessionID: SessionID(rawValue: UUID(uuidString: "0A1B2C3D-4E5F-4061-8273-8495A6B7C8D9")!),
      setup: setup, startedAt: Self.date, status: .completed,
      finishedAt: Self.date.addingTimeInterval(61)))
    p("runRunning", Run(
      id: RunID(rawValue: UUID(uuidString: "6F9619FF-8B86-D011-B42D-00C04FC964FF")!),
      projectID: "p", sessionID: SessionID(rawValue: UUID(uuidString: "0A1B2C3D-4E5F-4061-8273-8495A6B7C8D9")!),
      setup: setup, startedAt: Self.date))
    try (lines.joined(separator: "\n") + "\n").write(
      to: Self.golden.appending(path: "serde.tsv"), atomically: true, encoding: .utf8)
  }

  // MARK: The selector table

  /// Screens the sample app shows, as the iOS driver normalises them, built by hand after its
  /// SwiftUI (fixtures/sample-ios-app), plus the fake journey RunnerTests run on.
  static func screens() async throws -> [(String, Snapshot)] {
    var screens: [(String, Snapshot)] = []
    for name in ["welcome", "signIn", "home", "settings", "pay"] {
      let device = FakeDevice(screens: RunnerTests.journey, start: name)
      var snapshot = try await device.snapshot(of: "app", generation: 1, includingSystemSurfaces: true)
      snapshot = Snapshot(
        generation: 1, appID: "app", root: snapshot.root, system: snapshot.system,
        screen: snapshot.screen, takenAt: date)
      screens.append(("journey." + name, snapshot))
    }
    func tree(_ root: B, system: [B] = []) -> Snapshot {
      var number = 0
      return Snapshot(
        generation: 1, appID: "dev.crampet.SampleApp", root: root.node(&number),
        system: system.map { $0.node(&number) }, screen: Size(width: 402, height: 874),
        takenAt: date)
    }
    func app(_ children: [B], system: [B] = []) -> Snapshot {
      tree(B(.application, label: "SampleApp", y: 0, h: 874, children), system: system)
    }
    func tabs(selected: String) -> B {
      B(.tabBar, label: "Tab Bar", y: 791, h: 83, ["Home", "Pay", "Settings"].map {
        B(.tab, label: $0, y: 791, h: 49)
      })
    }
    func echoButton(_ label: String, id: String? = nil, y: Double) -> B {
      B(.button, id: id, label: label, y: y, [B(.staticText, label: label, text: label, y: y)])
    }
    func twinButton(_ label: String, id: String, y: Double) -> B {
      B(.button, id: id, label: label, y: y, [
        B(.button, id: id, label: label, y: y, [B(.staticText, label: label, text: label, y: y)])
      ])
    }
    screens.append(("app.welcome", app([
      B(.staticText, label: "Welcome to SampleApp", text: "Welcome to SampleApp", y: 200),
      echoButton("Sign in", id: "welcome.signIn", y: 600),
    ])))
    screens.append(("app.welcome-drifted", app([
      echoButton("Sign in", id: "welcome.start", y: 600),
      echoButton("Sign in later", y: 660),
    ])))
    screens.append(("app.sign-in", app([
      B(.navigationBar, label: "Sign in", y: 62, h: 54, [
        B(.button, label: "Back", y: 62, traits: [.enabled, .goesBack])
      ]),
      B(.textField, id: "signIn.email", placeholder: "Email", y: 200),
      B(.secureTextField, id: "signIn.password", value: "••••", placeholder: "Password", y: 260),
      echoButton("Continue", y: 340),
    ])))
    screens.append(("app.sign-in-two-continue", app([
      B(.textField, id: "signIn.email", value: "qa@example.com", y: 200, traits: [.enabled, .focused]),
      echoButton("Continue", y: 340),
      B(.link, label: "Continue", y: 400),
      B(.button, label: "Continue", y: 460),
    ])))
    screens.append(("app.otp", app([
      B(.staticText, label: "Enter the code we sent", text: "Enter the code we sent", y: 150),
      B(.textField, id: "otp.code", value: "12345", y: 200),
      B(.staticText, id: "otp.error", label: "That code isn't right", text: "That code isn't right", y: 250),
      echoButton("Verify", id: "otp.verify", y: 320),
    ])))
    screens.append(("app.home", app([
      B(.staticText, id: "home.greeting", label: "Welcome back, Ada", text: "Welcome back, Ada", y: 140),
      B(.staticText, label: "Your account is ready", text: "Your account is ready", y: 200),
      echoButton("Show details", y: 260),
      B(.button, label: "Got it", y: 700),
      tabs(selected: "Home"),
    ])))
    screens.append(("app.home-tip", app([
      B(.staticText, id: "home.greeting", label: "Welcome back, Ada", text: "Welcome back, Ada", y: 140),
      B(.container, label: "Tip", y: 600, [
        B(.staticText, label: "Your account  is\nready", text: "Your account is ready", y: 610),
        echoButton("Got it", y: 700),
        B(.button, label: "Got it", y: 740),
      ]),
      tabs(selected: "Home"),
    ])))
    screens.append(("app.details-sheet", app([
      B(.sheet, label: "Details", y: 100, h: 774, [
        B(.staticText, label: "Your account: Ada", text: "Your account: Ada", y: 200),
        B(.staticText, label: "Your account was created today", y: 240),
        twinButton("Close", id: "details.close", y: 120),
      ])
    ])))
    screens.append(("app.pay", app([
      B(.navigationBar, label: "Pay", y: 62, h: 54),
      B(.list, id: "pay.list", y: 116, h: 675, [
        B(.cell, y: 140, [echoButton("Single-use card", y: 140)]),
        B(.cell, y: 200, [echoButton("Saved cards", y: 200)]),
        B(.cell, y: 260, [echoButton("Single-use card history", y: 260)]),
      ]),
      tabs(selected: "Pay"),
    ])))
    screens.append(("app.single-use-card", app([
      B(.navigationBar, label: "Single-use card", y: 62, h: 54, [
        B(.button, label: "Pay", y: 62, traits: [.enabled, .goesBack])
      ]),
      B(.staticText, id: "suc.cardNumber", label: "4242 4242 4242 4242", text: "4242 4242 4242 4242", y: 200),
      echoButton("Generate", id: "suc.generate", y: 300),
      echoButton("Delete card", id: "suc.delete", y: 360),
      echoButton("Done", id: "suc.done", y: 420),
    ])))
    screens.append(("app.delete-alert", app([
      B(.alert, label: "Delete card?", y: 300, h: 200, [
        B(.staticText, label: "Delete card?", text: "Delete card?", y: 310),
        twinButton("Cancel", id: "suc.deleteCancel", y: 450),
        twinButton("Delete", id: "suc.delete", y: 450),
      ])
    ])))
    screens.append(("app.deleted-toast", app([
      B(.staticText, id: "suc.deleted", label: "Card deleted", text: "Card deleted", y: 200),
      B(.container, id: "toast", y: 760, [
        B(.staticText, id: "toast.message", label: "Card deleted", text: "Card deleted", y: 770)
      ]),
      echoButton("Done", id: "suc.done", y: 420),
      echoButton("Done", y: 480),
    ])))
    screens.append(("app.settings-save-password", app(
      [
        echoButton("Sign out", id: "settings.signOut", y: 300),
        tabs(selected: "Settings"),
      ],
      system: [
        B(.alert, label: "Save Password?", y: 300, h: 200, [
          B(.button, label: "Not Now", y: 450), B(.button, id: "settings.signOut", label: "Save", y: 450),
        ])
      ])))
    screens.append(("app.unicode", app([
      B(.staticText, label: "Cafe\u{301} au lait", text: "  Café\tau  lait ", y: 200),
      B(.button, id: "welcome.signIn", label: "Sign in", y: -200),
      B(.button, id: "welcome.signIn", label: "Sign in", y: 900),
    ])))
    return screens
  }

  /// One generated element, numbered in tree order when built.
  struct B {
    var role: Role
    var id: String?
    var label: String?
    var text: String?
    var value: String?
    var placeholder: String?
    var y: Double
    var h: Double
    var traits: ElementNode.Traits
    var children: [B]

    init(
      _ role: Role, id: String? = nil, label: String? = nil, text: String? = nil,
      value: String? = nil, placeholder: String? = nil, y: Double, h: Double = 44,
      traits: ElementNode.Traits = .enabled, _ children: [B] = []
    ) {
      (self.role, self.id, self.label, self.text, self.value, self.placeholder) =
        (role, id, label, text, value, placeholder)
      (self.y, self.h, self.traits, self.children) = (y, h, traits, children)
    }

    func node(_ number: inout Int) -> ElementNode {
      number += 1
      let ref = ElementRef(number)
      var nodes: [ElementNode] = []
      for child in children { nodes.append(child.node(&number)) }
      return ElementNode(
        ref: ref, role: role, nativeType: role.rawValue, identifier: id, label: label, text: text,
        value: value, placeholder: placeholder, frame: Rect(x: 16, y: y, width: 370, height: h),
        traits: traits, children: nodes)
    }
  }

  static func describe(_ match: SelectorMatcher.Match) -> String {
    switch match {
    case .one(let node): "one \(node.ref.rawValue)"
    case .none: "none"
    case .ambiguous(let nodes): "ambiguous " + nodes.map(\.ref.rawValue).joined(separator: ",")
    }
  }

  @Test func selectorTable() async throws {
    let screens = try await Self.screens()
    var snapshots = "{"
    snapshots += screens.map { "\"\($0.0)\":\(Self.json($0.1))" }.joined(separator: ",\n")
    try (snapshots + "}\n").write(
      to: Self.golden.appending(path: "snapshots.json"), atomically: true, encoding: .utf8)
    let matcher = SelectorMatcher { variable in
      switch variable {
      case .value("TEST_USER_EMAIL"): "qa@example.com"
      case .runID: "run-1"
      case .platform: "ios"
      default: throw CrampetError(code: .invalidArguments, message: "no \(variable)")
      }
    }
    let flowsFolder = Self.root.appending(path: "fixtures/sample-ios-app/.crampet/flows")
    let files = FileManager.default.enumerator(at: flowsFolder, includingPropertiesForKeys: nil)!
      .compactMap { $0 as? URL }.filter { $0.path.hasSuffix(".flow.yaml") }
      .sorted { $0.path < $1.path }
    var lines = ["flow\tstep\tscreen\tmatch\tsource\tnearest"]
    for file in files {
      let flow = try Flow(yaml: String(contentsOf: file, encoding: .utf8))
      for step in flow.steps {
        let target: Step.Target? =
          step.action.target ?? step.action.selector.map { Step.Target($0) }
        guard let target, target.selector.point == nil else { continue }
        for (name, snapshot) in screens {
          let answer: String
          let source: String
          do {
            let (match, from) = try matcher.match(target, in: snapshot)
            answer = Self.describe(match)
            source = if case .fallback(let index) = from { "fallback\(index)" } else { "selector" }
          } catch let error as CrampetError {
            (answer, source) = ("error \(error.code.rawValue)", "-")
          }
          let nearest = matcher.nearest(to: target.selector, in: snapshot).map { candidate in
            candidate.node.ref.rawValue + ":"
              + candidate.likenesses.map { "\($0.key?.rawValue ?? "role").\($0.kind)" }
              .joined(separator: "+")
          }.joined(separator: " ")
          lines.append(
            "\(flow.id)\t\(step.id)\t\(name)\t\(answer)\t\(source)\t\(nearest.isEmpty ? "-" : nearest)")
        }
      }
    }
    try (lines.joined(separator: "\n") + "\n").write(
      to: Self.golden.appending(path: "selector-table.tsv"), atomically: true, encoding: .utf8)
  }
}
