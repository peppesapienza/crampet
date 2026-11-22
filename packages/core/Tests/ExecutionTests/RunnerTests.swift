import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation
import Synchronization
import Testing

/// `Runner` against a fake app: what each step does, what results and evidence it keeps, and
/// where it stops.
struct RunnerTests {
  static let journey: [String: [FakeElement]] = [
    "welcome": [.button("Sign in", id: "welcome.signIn", next: "signIn")],
    "signIn": [
      .field("signIn.email"), .field("signIn.password", secure: true),
      .button("Continue", next: "home"),
    ],
    "home": [
      .text("Welcome back", id: "home.greeting"),
      FakeElement(role: .tab, label: "Settings", next: "settings"),
      .button("Pay", next: "pay"),
    ],
    "settings": [.button("Sign out", id: "settings.signOut")],
    "pay": (1...20).map { .row("Row \($0)") },
  ]

  @Test func runsTheFixtureFlow() async throws {
    let source = try String(contentsOf: Self.fixtureFlow, encoding: .utf8)
    let flow = try Flow(yaml: source, source: Self.fixtureFlow.lastPathComponent)
    let device = FakeDevice(screens: Self.journey, start: "welcome", appState: .notRunning)
    let events = Mutex<[RunEvent]>([])

    let result = try await runner(device).run(
      flow, on: session(device), variables: Self.variables
    ) { event in
      events.withLock { $0.append(event) }
    }

    #expect(result.status == .passed)
    #expect(result.divergence == nil)
    #expect(result.steps.map(\.path.description) == ["s1", "s2", "s3", "s4", "s5", "s6"])
    #expect(result.steps.allSatisfy { $0.status == .passed && $0.warnings.isEmpty })
    #expect(result.steps.allSatisfy { $0.snapshot != nil && $0.screenshot == nil })
    #expect(
      device.log == [
        "prevent system prompts", "uninstall", "install App.app",
        "launch -crampetTestMode -crampetDisableAnimations",
        #"tap identifier="welcome.signIn""#,
        #"type replacing into identifier="signIn.email""#,
        #"type replacing into identifier="signIn.password""#,
        #"tap type=button label="Continue""#, #"tap type=tab label="Settings""#,
      ])
    #expect(device.value(of: "signIn.email") == "qa@example.com")
    #expect(device.value(of: "signIn.password") == Self.password)
    #expect(events.withLock { $0.count } == 12)

    // The secret was typed, but nothing the run reports holds it: the field's value is redacted.
    let password = result.steps[2].snapshot?.root.children.first {
      $0.identifier == "signIn.password"
    }
    #expect(password?.value == "${secrets.TEST_USER_PASSWORD}")
    let reported = try String(decoding: JSONEncoder().encode(result), as: UTF8.self)
    #expect(!reported.contains(Self.password))
    #expect(!events.withLock { "\($0)" }.contains(Self.password))
  }

  @Test func theFixtureFlowRunsInItsEnvironment() async throws {
    // As Engine wires `crampet run --env local`: the environment crampet.yaml declares, and its
    // gitignored env/local.env (here a copy of the fixture's .crampet with one) giving the email
    // and the password (D39–D41).
    let fixture = Self.fixtureFlow.deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent()
    let crampet = FileManager.default.temporaryDirectory
      .appending(path: "crampet-run-\(UUID().uuidString)").appending(path: ".crampet")
    try FileManager.default.createDirectory(
      at: crampet.appending(path: "env"), withIntermediateDirectories: true)
    try FileManager.default.copyItem(
      at: fixture.appending(path: "crampet.yaml"), to: crampet.appending(path: "crampet.yaml"))
    try Data(
      "TEST_USER_EMAIL=qa@example.com\nSECRET_TEST_USER_PASSWORD=\"\(Self.password)\"\n".utf8
    ).write(to: crampet.appending(path: EnvironmentFile.path(of: "local")))

    let config = try ProjectConfig(
      yaml: String(contentsOf: crampet.appending(path: "crampet.yaml"), encoding: .utf8))
    let file = EnvironmentFile(
      directory: crampet, environment: "local",
      declaration: try config.environment(named: "local"))
    let variables = Variables(
      values: try ProjectVariables(file: file, environment: [:]).values(), runID: "run-1",
      timestamp: "20261012T120000", platform: .ios,
      secret: ProjectSecrets(file: file, environment: [:]).secret)
    let library = try FlowLibrary(files: [
      "auth/sign-in-open-settings.flow.yaml": String(contentsOf: Self.fixtureFlow, encoding: .utf8)
    ])
    let selection = try library.selecting(environment: "local")
    try variables.check(selection.flows, in: library)
    let flow = try #require(selection.flows.first)
    let device = FakeDevice(screens: Self.journey, start: "welcome", appState: .notRunning)
    let events = Mutex<[RunEvent]>([])

    let result = try await runner(device).run(flow, on: session(device), variables: variables) {
      event in events.withLock { $0.append(event) }
    }

    #expect(result.status == .passed)
    #expect(device.value(of: "signIn.email") == "qa@example.com")
    #expect(device.value(of: "signIn.password") == Self.password)
    let reported = try String(decoding: JSONEncoder().encode(result), as: UTF8.self)
    #expect(!reported.contains(Self.password))
    #expect(!events.withLock { "\($0)" }.contains(Self.password))
  }

  @Test func aFallbackMatchPassesWithDrift() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { id: welcome.start }, fallbacks: [{ label: "Sign in" }] } }"#
    )
    let result = try await run(flow, on: FakeDevice(screens: Self.journey, start: "welcome"))
    #expect(result.status == .passed)
    #expect(result.steps.first?.warnings == [.selectorDrift(fallback: 0)])
  }

  @Test func aFailingStepStopsTheRunWithEvidence() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Home shows, assertVisible: { selector: { id: home.greeting } }, timeoutMs: 200 }"#,
      #"- { id: s3, intent: Never runs, tapOn: { selector: { label: "Continue" } } }"#)
    let device = FakeDevice(screens: Self.journey, start: "welcome")
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    #expect(result.steps.map(\.status) == [.passed, .failed])
    let divergence = try #require(result.divergence)
    #expect(divergence.path.description == "s2")
    #expect(divergence.intent == "Home shows")
    #expect(divergence.error.code == .targetNotFound)
    #expect(divergence.error.message.contains(#"{ id: "home.greeting" }"#))
    #expect(divergence.snapshot != nil && divergence.screenshot != nil)
    #expect(divergence.appState == .foreground && divergence.crash == nil)
    #expect(!device.log.contains { $0.contains("Continue") })
  }

  @Test func anOptionalStepThatDoesNotShowIsSkipped() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Dismiss the tip, tapOn: { selector: { label: "Got it" } }, optional: true, timeoutMs: 100 }"#,
      #"- { id: s2, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#)
    let result = try await run(flow, on: FakeDevice(screens: Self.journey, start: "welcome"))
    #expect(result.status == .passed)
    #expect(result.steps.map(\.status) == [.skipped, .passed])
    #expect(result.steps.first?.error?.code == .targetNotFound)
  }

  @Test func aKnownInterruptionIsAnsweredAndRecorded() async throws {
    let device = FakeDevice(screens: Self.journey, start: "signIn", prompts: ["home": Self.rating])
    let flow = try Self.flow(
      #"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
      #"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#)
    let result = try await run(flow, on: device)

    // The prompt came up with the tap that left the sign-in screen: that step answers it.
    #expect(result.status == .passed)
    #expect(
      result.steps.map(\.warnings) == [[.interruption(alert: Self.rating, pressed: "Later")], []])
    #expect(device.log.contains(#"answer "Enjoying the app?" with tapButton("Later")"#))
    #expect(device.screen == "settings")
  }

  @Test func systemPromptsArePreventedUnlessTheFlowShowsThem() async throws {
    let savePassword = DeviceAlert(
      title: "Save Password?", message: nil, buttons: ["Not Now", "Save"])
    let steps = [
      #"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
      #"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#,
    ]
    let prevented = FakeDevice(
      screens: Self.journey, start: "signIn", preventable: ["home": savePassword])
    let result = try await run(try Self.flow(steps[0], steps[1]), on: prevented)
    #expect(result.status == .passed)
    #expect(result.steps.allSatisfy { $0.warnings.isEmpty })
    #expect(prevented.log.first == "prevent system prompts")

    // Shown, the prompt is the flow's to answer: without a step for it, it's in the way.
    let shown = "preconditions: { systemPrompts: show }"
    let unanswered = try await run(
      try Self.flow(preconditions: shown, steps[0], steps[1]),
      on: FakeDevice(screens: Self.journey, start: "signIn", preventable: ["home": savePassword]))
    #expect(unanswered.divergence?.error.message.contains("Save Password?") == true)

    let answered = FakeDevice(
      screens: Self.journey, start: "signIn", preventable: ["home": savePassword])
    let flow = try Self.flow(
      preconditions: shown, steps[0],
      "- { id: s2, intent: Keep it unsaved, handleAlert: { action: dismiss } }",
      steps[1].replacing("s2", with: "s3"))
    #expect(try await run(flow, on: answered).status == .passed)
    #expect(answered.log.first == "show system prompts")
    #expect(answered.log.contains(#"answer "Save Password?" with dismiss"#))
  }

  @Test func aCalledFlowKeepsItsCallersSystemPromptsUnlessItSays() async throws {
    let silent = try Self.flow(
      id: "silent", #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#)
    let showing = try Self.flow(
      id: "showing", preconditions: "preconditions: { systemPrompts: show }",
      #"- { id: s1, intent: Email, inputText: { selector: { id: signIn.email }, text: "a" } }"#)
    let flow = try Self.flow(
      preconditions: "preconditions: { systemPrompts: show }",
      "- { id: s1, intent: Call silent, runFlow: { ref: silent } }",
      "- { id: s2, intent: Call showing, runFlow: { ref: showing } }")
    let device = FakeDevice(screens: Self.journey, start: "welcome")
    #expect(try await run(flow, on: device, flows: [silent, showing]).status == .passed)
    // The flow shows them; `silent` says nothing, so it doesn't switch them back off.
    #expect(
      device.log.filter { $0.hasSuffix("system prompts") } == [
        "show system prompts", "show system prompts",
      ])
  }

  @Test func aTapAPromptSwallowedIsDoneAgain() async throws {
    var screens = Self.journey
    screens["home"]?[1].prompt = Self.rating
    let device = FakeDevice(screens: screens, start: "home")
    let flow = try Self.flow(
      #"- { id: s1, intent: Open Settings, tapOn: { selector: { role: tab, label: "Settings" } } }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    #expect(result.steps.first?.warnings == [.interruption(alert: Self.rating, pressed: "Later")])
    #expect(device.log.filter { $0.hasPrefix("tap") }.count == 2)
    #expect(device.screen == "settings")
  }

  @Test func aRefusedTapIsRetriedWithinTheTimeout() async throws {
    var screens = Self.journey
    screens["welcome"]?[0].refusesOnce = true
    let device = FakeDevice(screens: screens, start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    #expect(device.log.dropFirst().map { $0.prefix(6) } == ["refuse", "tap id"])
    #expect(device.screen == "signIn")
  }

  @Test func aStepAfterAnActionStartsFromTheScreenItEndedOn() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } } }"#)
    var asked: [Duration: Int] = [:]
    for reuseWindow in [Duration.zero, .seconds(60)] {
      let device = FakeDevice(screens: Self.journey, start: "welcome")
      let session = DeviceSession(
        appID: "dev.example.app", driver: device, settleTimeout: .milliseconds(100),
        pollInterval: .milliseconds(10), reuseWindow: reuseWindow)
      let result = try await runner(device).run(flow, on: session, variables: Self.variables)
      #expect(result.status == .passed)
      asked[reuseWindow] = device.snapshots
    }
    // s2 finds "Continue" on the screen s1's tap settled on.
    #expect(asked[.seconds(60)] == asked[.zero].map { $0 - 1 })
  }

  /// The journey with a title on the sign-in screen and its Continue button (at y 280 once still)
  /// sliding into place over `snapshots` snapshots, 10 points each.
  private static func journeyWithAMovingButton(until snapshots: Int) -> [String: [FakeElement]] {
    var screens = journey
    screens["signIn"] = [.text("Enter your details", id: "signIn.title")] + screens["signIn"]!
    screens["signIn"]![3].movesUntilSnapshot = snapshots
    return screens
  }

  @Test func aTargetThatKeepsMovingIsNotActedOnUntilItHoldsStill() async throws {
    let device = FakeDevice(screens: Self.journeyWithAMovingButton(until: 5), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    // At rest from the fifth snapshot on: the tap used the frame two snapshots in a row agreed on.
    #expect(device.tappedFrames.last?.y == 330)
    #expect(device.screen == "home")
  }

  @Test func aTargetThatNeverHoldsStillFailsTheStepWithoutBeingTapped() async throws {
    let device = FakeDevice(
      screens: Self.journeyWithAMovingButton(until: .max), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } }, timeoutMs: 300 }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    #expect(result.divergence?.error.code == .targetNotFound)
    #expect(device.tappedFrames.count == 1, "only the first tap")
    #expect(device.screen == "signIn")
  }

  @Test func aScreenCommittedSettledIsEnoughToActOn() async throws {
    // assertText polls, so what it commits counts as settled: the tap after it doesn't wait for a
    // second sighting of the still moving button, and uses the frame that snapshot showed.
    let device = FakeDevice(screens: Self.journeyWithAMovingButton(until: 50), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Title, assertText: { selector: { id: signIn.title }, contains: "details" } }"#,
      #"- { id: s3, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#)
    let session = DeviceSession(
      appID: "dev.example.app", driver: device, settleTimeout: .milliseconds(100),
      pollInterval: .milliseconds(10), reuseWindow: .seconds(60))
    let result = try await runner(device).run(flow, on: session, variables: Self.variables)

    #expect(result.status == .passed)
    // Snapshot 1 is s1's find, 2 its tap's first change, 3 and 4 s2's (a check after a first
    // change holds on two): 280 + 4 × 10.
    #expect(device.tappedFrames.last?.y == 320)
  }

  @Test func anAssertionAfterAnActionWaitsForItsTargetToHoldStill() async throws {
    // The tap ends on a screen that's still moving, where an element of the outgoing one could
    // match too: one sighting isn't enough to pass on.
    let device = FakeDevice(screens: Self.journeyWithAMovingButton(until: 5), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    // Snapshot 1 is s1's find, 2 its tap's first change; the button is at rest from the fifth.
    #expect(device.snapshots >= 6)
  }

  @Test func anAssertionOnATargetThatNeverHoldsStillFails() async throws {
    let device = FakeDevice(
      screens: Self.journeyWithAMovingButton(until: .max), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } }, timeoutMs: 300 }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    #expect(result.divergence?.error.code == .targetNotFound)
  }

  @Test func aSettledScreenNeverStandsForAnAbsence() async throws {
    // "Sign in" isn't on the screen the tap settled on, but only a new snapshot can say it's gone.
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } } }"#)
    var asked: [Duration: Int] = [:]
    for reuseWindow in [Duration.zero, .seconds(60)] {
      let device = FakeDevice(screens: Self.journey, start: "welcome")
      let session = DeviceSession(
        appID: "dev.example.app", driver: device, settleTimeout: .milliseconds(100),
        pollInterval: .milliseconds(10), reuseWindow: reuseWindow)
      let result = try await runner(device).run(flow, on: session, variables: Self.variables)
      #expect(result.status == .passed)
      asked[reuseWindow] = device.snapshots
    }
    #expect(asked[.seconds(60)] == asked[.zero])
  }

  @Test func anAbsenceAfterAnActionHoldsOnTwoSnapshotsInARow() async throws {
    // Snapshot 1 is s1's find, 2 its tap's first change; the banner is in from the fourth, so the
    // third alone would have passed s2.
    var screens = Self.journey
    var banner = FakeElement.text("Out of stock", id: "home.outOfStock")
    banner.appearsAtSnapshot = 4
    screens["home"]!.append(banner)
    let device = FakeDevice(screens: screens, start: "signIn")
    let flow = try Self.flow(
      #"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
      #"- { id: s2, intent: In stock, assertNotVisible: { selector: { id: home.outOfStock } }, timeoutMs: 300 }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    #expect(result.divergence?.error.code == .assertionFailed)
  }

  @Test func aTextCheckAfterAnActionHoldsOnTwoSnapshotsInARow() async throws {
    // The outgoing total shows on snapshot 3 alone; from the fourth the screen shows the new one.
    var screens = Self.journey
    var old = FakeElement.text("10", id: "home.total")
    old.goneAtSnapshot = 4
    var new = FakeElement.text("12", id: "home.total")
    new.appearsAtSnapshot = 4
    screens["home"]! += [old, new]
    let device = FakeDevice(screens: screens, start: "signIn")
    let flow = try Self.flow(
      #"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
      #"- { id: s2, intent: Total, assertText: { selector: { id: home.total }, equals: "10" }, timeoutMs: 300 }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    #expect(result.divergence?.error.code == .assertionFailed)
  }

  @Test func driftIsRecordedOnlyFromTheMatchActedOn() async throws {
    // On the tap's first change only the fallback matches; the button the selector names is in
    // from the third snapshot, and that's what the step taps.
    var screens = Self.journey
    var submit = FakeElement.button("Submit", id: "signIn.submit", next: "home")
    submit.appearsAtSnapshot = 3
    screens["signIn"]!.append(submit)
    let device = FakeDevice(screens: screens, start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Submit, tapOn: { selector: { id: signIn.submit }, fallbacks: [{ label: "Continue" }] } }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    #expect(result.steps.last?.warnings == [])
    #expect(device.tappedFrames.last?.y == 280, "Submit, below Continue")
  }

  @Test func anotherElementInTheSameSpotDoesNotConfirmATarget() async throws {
    // Snapshot 2, the tap's first change, has the outgoing Continue (the fallback) where Submit
    // shows from snapshot 3: the same frame, but not the same element, so a fourth confirms it.
    var screens = Self.journey
    screens["signIn"]![2].goneAtSnapshot = 3
    var submit = FakeElement.button("Submit", id: "signIn.submit", next: "home")
    submit.appearsAtSnapshot = 3
    screens["signIn"]!.append(submit)
    let device = FakeDevice(screens: screens, start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Submit, tapOn: { selector: { id: signIn.submit }, fallbacks: [{ label: "Continue" }] } }"#
    )
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    // 1 is s1's find, 2 its tap's change, 3 and 4 s2's find, 5 its tap's change.
    #expect(device.snapshots == 5)
  }

  @Test func anAbsenceAfterAnActionPassesWithATimeoutShorterThanASnapshot() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } }, timeoutMs: 30 }"#
    )
    let device = FakeDevice(
      screens: Self.journey, start: "welcome", snapshotTakes: .milliseconds(50))
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
  }

  @Test func aScrollAfterAnActionStartsFromAQuietScreen() async throws {
    // Snapshot 2 is the tap's first change; the button is at rest from the fifth, and the scroll
    // reads the screen only once two snapshots agree.
    let device = FakeDevice(screens: Self.journeyWithAMovingButton(until: 5), start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Form, scrollUntilVisible: { selector: { label: "Continue" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .passed)
    #expect(device.snapshots >= 6)
  }

  @Test func aRefusedTapOnAReusedScreenIsFoundAgainOnANewOne() async throws {
    var screens = Self.journey
    screens["signIn"]?[2].refusesOnce = true
    let device = FakeDevice(screens: screens, start: "welcome")
    let flow = try Self.flow(
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#)
    let session = DeviceSession(
      appID: "dev.example.app", driver: device, settleTimeout: .milliseconds(100),
      pollInterval: .milliseconds(10), reuseWindow: .seconds(60))
    let result = try await runner(device).run(flow, on: session, variables: Self.variables)

    #expect(result.status == .passed)
    #expect(device.log.suffix(2).map { $0.prefix(6) } == ["refuse", "tap ty"])
    #expect(device.screen == "home")
  }

  @Test func anUnknownPromptFailsTheWaitingStep() async throws {
    let paste = DeviceAlert(
      title: "“App” would like to paste", message: nil, buttons: ["Don’t Allow", "Allow"])
    let device = FakeDevice(screens: Self.journey, start: "signIn", prompts: ["home": paste])
    let flow = try Self.flow(
      #"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
      #"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    let error = try #require(result.divergence?.error)
    #expect(error.code == .targetNotFound)
    #expect(
      error.message.contains(#""“App” would like to paste" with buttons "Don’t Allow", "Allow""#))
    #expect(!device.log.contains { $0.hasPrefix("answer") })
  }

  @Test func aCalledFlowRunsItsPreconditionsWithTheCallersVars() async throws {
    let signIn = try Self.flow(
      id: "auth.sign-in",
      preconditions: """
        preconditions:
          launchApp: { clearState: true }
          permissions: { photos: allow }
        """,
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
      #"- { id: s2, intent: Email, inputText: { selector: { id: signIn.email }, text: "${vars.EMAIL}" } }"#
    )
    let flow = try Self.flow(
      #"- { id: s1, intent: Be on sign-in, runFlow: { ref: auth.sign-in, vars: { EMAIL: "x+${run.id}@example.com" } } }"#,
      #"- { id: s2, intent: Append, inputText: { text: "!", mode: append } }"#)
    let device = FakeDevice(screens: Self.journey, start: "home")
    let result = try await run(flow, on: device, flows: [signIn])

    #expect(result.status == .passed)
    #expect(result.steps.map(\.path.description) == ["s1/s1", "s1/s2", "s1", "s2"])
    #expect(result.steps.map(\.flowID.rawValue) == ["auth.sign-in", "auth.sign-in", "t", "t"])
    #expect(result.steps[2].snapshot == nil)
    #expect(
      Array(device.log.prefix(5)) == [
        "prevent system prompts", "uninstall", "install App.app", "permission photos granted",
        "launch ",
      ])
    #expect(device.value(of: "signIn.email") == "x+run-1@example.com!")
  }

  @Test func flowsThatCallEachOtherEndInAnError() async throws {
    let a = try Self.flow(id: "loop.a", #"- { id: s1, intent: B, runFlow: { ref: loop.b } }"#)
    let b = try Self.flow(id: "loop.b", #"- { id: s1, intent: A, runFlow: { ref: loop.a } }"#)
    let result = try await run(
      a, on: FakeDevice(screens: Self.journey, start: "welcome"), flows: [a, b])
    #expect(result.status == .error)
    #expect(result.divergence?.path.description == "s1/s1")
    #expect(result.divergence?.error.code == .flowInvalid)
    #expect(result.divergence?.error.message.contains("loop.a → loop.b → loop.a") == true)
  }

  @Test func assertTextComparesWhatTheElementShows() async throws {
    let device = FakeDevice(screens: Self.journey, start: "home")
    let passing = try Self.flow(
      #"- { id: s1, intent: Greeting, assertText: { selector: { id: home.greeting }, contains: "back" } }"#
    )
    #expect(try await run(passing, on: device).status == .passed)

    let failing = try Self.flow(
      #"- { id: s1, intent: Greeting, assertText: { selector: { id: home.greeting }, equals: "Welcome" }, timeoutMs: 100 }"#
    )
    let result = try await run(failing, on: device)
    #expect(result.status == .failed)
    #expect(result.divergence?.error.code == .assertionFailed)
    #expect(
      result.divergence?.error.message.contains(#"shows "Welcome back", not "Welcome""#) == true)
  }

  @Test func assertNotVisibleWaitsForTheElementToGo() async throws {
    let device = FakeDevice(screens: Self.journey, start: "home")
    let gone = try Self.flow(
      #"- { id: s1, intent: No sign-in, assertNotVisible: { selector: { label: "Sign in" } } }"#)
    #expect(try await run(gone, on: device).status == .passed)

    let shown = try Self.flow(
      #"- { id: s1, intent: No Pay, assertNotVisible: { selector: { label: "Pay" } }, timeoutMs: 100 }"#
    )
    let result = try await run(shown, on: device)
    #expect(result.divergence?.error.code == .assertionFailed)
  }

  @Test func scrollUntilVisibleScrollsToTheTargetOrTheEnd() async throws {
    let device = FakeDevice(screens: Self.journey, start: "pay")
    let reachable = try Self.flow(
      #"- { id: s1, intent: Find row 18, scrollUntilVisible: { selector: { text: "Row 18" } } }"#)
    #expect(try await run(reachable, on: device).status == .passed)
    // 20 rows of 60 points from y 100 on an 800-point screen: two 280-point swipes show row 18.
    #expect(device.log.filter { $0 == "swipe" }.count == 2)

    let missing = try Self.flow(
      #"- { id: s1, intent: Find row 99, scrollUntilVisible: { selector: { text: "Row 99" } } }"#)
    let result = try await run(missing, on: device)
    #expect(result.divergence?.error.code == .targetNotFound)
    #expect(result.divergence?.error.message.contains("reached the end") == true)
  }

  @Test func scrollUntilVisibleReportsAnAmbiguousTargetAtTheEnd() async throws {
    var screens = Self.journey
    screens["pay"]?.append(.row("Row 20"))
    let device = FakeDevice(screens: screens, start: "pay")
    let twice = try Self.flow(
      #"- { id: s1, intent: Find row 20, scrollUntilVisible: { selector: { text: "Row 20" } } }"#)
    let result = try await run(twice, on: device)
    #expect(result.divergence?.error.code == .ambiguousSelector)
    #expect(result.divergence?.error.message.hasPrefix("2 elements on screen match") == true)
  }

  @Test func aCrashIsInTheDivergence() async throws {
    var screens = Self.journey
    screens["home"]?.append(FakeElement(role: .button, label: "Crash", crashes: true))
    let device = FakeDevice(screens: screens, start: "home")
    let flow = try Self.flow(
      #"- { id: s1, intent: Crash it, tapOn: { selector: { label: "Crash" } } }"#,
      #"- { id: s2, intent: Settings, tapOn: { selector: { label: "Settings" } } }"#)
    let result = try await run(flow, on: device)

    #expect(result.status == .failed)
    let divergence = try #require(result.divergence)
    // The tap's own settling finds the app gone.
    #expect(divergence.path.description == "s1")
    #expect(divergence.error.code == .appNotRunning)
    #expect(divergence.appState == .notRunning)
    #expect(divergence.crash?.exception == "EXC_BREAKPOINT (SIGTRAP)")
  }

  @Test func aMissingVariableInThePreconditionsIsAnError() async throws {
    let flow = try Self.flow(
      preconditions: #"preconditions: { launchApp: { arguments: ["-user", "${vars.USER}"] } }"#,
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#)
    let result = try await run(flow, on: FakeDevice(screens: Self.journey, start: "welcome"))
    #expect(result.status == .error)
    #expect(result.steps.isEmpty)
    #expect(result.divergence?.path == .preconditions)
    #expect(result.divergence?.error.code == .invalidArguments)
  }

  @Test func everyStepScreenshotsWhenConfigured() async throws {
    let flow = try Self.flow(
      #"- { id: s1, intent: Sign out, tapOn: { selector: { label: "Sign out" } } }"#,
      "- { id: s2, intent: Hide the keyboard, hideKeyboard: {} }")
    let device = FakeDevice(screens: Self.journey, start: "settings")
    let result = try await runner(device, screenshots: .everyStep).run(
      flow, on: session(device), variables: Self.variables)
    #expect(result.steps.allSatisfy { $0.screenshot != nil })
    // The fake's Sign out goes nowhere: the tap changed nothing.
    #expect(result.steps.first?.warnings == [.noEffect])
  }

  // MARK: - Helpers

  static let password = "correct horse battery staple"

  /// A prompt the project lists under `interruptions` in its `crampet.yaml`.
  static let rating = DeviceAlert(
    title: "Enjoying the app?", message: nil, buttons: ["Rate", "Later"])

  static let variables = Variables(
    values: ["TEST_USER_EMAIL": "qa@example.com"], runID: "run-1", timestamp: "20261012T120000",
    platform: .ios
  ) { name in
    guard name == "TEST_USER_PASSWORD" else {
      throw CrampetError(code: .secretNotFound, message: "No secret \(name)")
    }
    return password
  }

  static let fixtureFlow = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
    .appending(path: "fixtures/sample-ios-app/.crampet/flows/auth/sign-in-open-settings.flow.yaml")

  /// A flow with id `t` (or `id`) and these steps, one flow-style YAML mapping each.
  static func flow(id: String = "t", preconditions: String? = nil, _ steps: String...) throws
    -> Flow
  {
    let yaml = """
      crampet: 0
      id: \(id)
      name: Test
      intent: Test the runner
      \(preconditions ?? "")
      steps:
      \(steps.map { "  " + $0 }.joined(separator: "\n"))
      """
    return try Flow(yaml: yaml)
  }

  private func runner(
    _ device: FakeDevice, flows: [Flow] = [],
    screenshots: Runner.Configuration.Screenshots = .divergence
  ) -> Runner {
    Runner(
      app: AppUnderTest(appID: "dev.example.app", build: URL(filePath: "/builds/App.app")),
      device: DeviceID("fake"), lifecycle: device, flows: FlowList(flows),
      configuration: Runner.Configuration(
        defaultTimeout: .seconds(1),
        interruptions: [Interruption(title: Self.rating.title ?? "", press: "Later")],
        screenshots: screenshots))
  }

  private func session(_ device: FakeDevice) -> DeviceSession {
    DeviceSession(
      appID: "dev.example.app", driver: device, settleTimeout: .milliseconds(100),
      pollInterval: .milliseconds(10))
  }

  private func run(_ flow: Flow, on device: FakeDevice, flows: [Flow] = []) async throws
    -> RunResult
  {
    try await runner(device, flows: flows).run(flow, on: session(device), variables: Self.variables)
  }
}

/// Flows by id, for `runFlow`.
private struct FlowList: FlowSource {
  let flows: [FlowID: Flow]

  init(_ flows: [Flow]) {
    self.flows = Dictionary(uniqueKeysWithValues: flows.map { ($0.id, $0) })
  }

  func flow(_ id: FlowID) async throws -> Flow {
    guard let flow = flows[id] else {
      throw CrampetError(code: .flowInvalid, message: "No flow \(id)")
    }
    return flow
  }
}

extension RunnerTests {
  @Test func evidenceIsNamedInRunOrder() async throws {
    let signIn = try Self.flow(
      id: "auth.sign-in",
      #"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#)
    let flow = try Self.flow(
      id: "pay.card",
      "- { id: s1, intent: Sign in, runFlow: { ref: auth.sign-in } }",
      #"- { id: s2, intent: Missing, tapOn: { selector: { label: "Nope" } }, timeoutMs: 100 }"#)
    let result = try await run(
      flow, on: FakeDevice(screens: Self.journey, start: "welcome"), flows: [signIn])

    #expect(
      result.evidenceFiles.map(\.path) == [
        "pay.card/001-s1~s1.snapshot.json",
        // 002 is the runFlow step, which keeps no evidence of its own.
        "pay.card/003-s2.snapshot.json",
        "pay.card/divergence.snapshot.json",
        "pay.card/divergence.png",
      ])
    #expect(
      result.evidenceFiles.map { EvidenceFile.Kind(path: $0.path) } == [
        .step, .step, .divergence, .divergence,
      ])
    #expect(EvidenceFile.Kind(path: "pay.card/crash.ips") == .crash)
  }
}
