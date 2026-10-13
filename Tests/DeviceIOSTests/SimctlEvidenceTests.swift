import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// Settings, permissions, video, app logs and crash reports on `SimctlLifecycle`.
struct SimctlEvidenceTests {
  static let device = DeviceID("U")
  static let appID = "dev.crampet.fixtures.sampleapp"

  // MARK: Settings and permissions

  @Test func prepareSetsAppearanceAndStatusBar() async throws {
    let runner = FakeProcessRunner()
    try await SimctlLifecycle(runner: runner).prepare(
      Self.device, settings: DeviceSettings(appearance: .dark, statusBar: .clean))
    #expect(
      runner.xcrunArguments == [
        ["simctl", "ui", "U", "appearance", "dark"],
        [
          "simctl", "status_bar", "U", "override", "--time", "9:41", "--batteryLevel", "100",
          "--batteryState", "charged", "--wifiMode", "active", "--wifiBars", "3",
          "--cellularMode", "active", "--cellularBars", "4", "--dataNetwork", "wifi",
        ],
      ])
  }

  @Test func prepareLeavesUnsetSettingsAlone() async throws {
    let runner = FakeProcessRunner()
    try await SimctlLifecycle(runner: runner).prepare(Self.device, settings: DeviceSettings())
    #expect(runner.commands.isEmpty)
  }

  @Test func setsPermissionsThroughPrivacy() async throws {
    let runner = FakeProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    try await lifecycle.setPermission(.photosAddOnly, .granted, appID: "app", on: Self.device)
    try await lifecycle.setPermission(.locationAlways, .denied, appID: "app", on: Self.device)
    try await lifecycle.setPermission(.contacts, .notDetermined, appID: "app", on: Self.device)
    #expect(
      runner.xcrunArguments == [
        ["simctl", "privacy", "U", "grant", "photos-add", "app"],
        ["simctl", "privacy", "U", "revoke", "location-always", "app"],
        ["simctl", "privacy", "U", "reset", "contacts", "app"],
      ])
  }

  @Test(arguments: [Permission.camera, .notifications])
  func permissionsSimctlCantSetAreUnsupported(permission: Permission) async {
    let runner = FakeProcessRunner()
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).setPermission(
        permission, .granted, appID: "app", on: Self.device)
    }
    #expect(error?.code == .unsupported)
    #expect(runner.commands.isEmpty)
  }

  // MARK: Video

  @Test func videoStartsOnceSimctlSaysSoAndStopsWithSIGINT() async throws {
    let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID()).mp4")
    defer { try? FileManager.default.removeItem(at: file) }
    let runner = FakeProcessRunner { command, output in
      try Data("Recording started\n".utf8).write(to: output!)
      return FakeRunningProcess { signal in
        if signal == SIGINT { try? Data("video".utf8).write(to: file) }
      }
    }
    let recording = try await SimctlLifecycle(runner: runner).startVideo(
      on: Self.device, to: file)
    #expect(
      runner.xcrunArguments == [
        ["simctl", "io", "U", "recordVideo", "--codec=h264", "--force", file.path]
      ])
    try await recording.stop()
    #expect(try Data(contentsOf: file) == Data("video".utf8))
  }

  @Test func videoThatExitsBeforeStartingFails() async throws {
    let runner = FakeProcessRunner { _, output in
      try Data("Invalid device: U\n".utf8).write(to: output!)
      let process = FakeRunningProcess()
      process.exit.finish(1)
      return process
    }
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).startVideo(
        on: Self.device, to: URL(filePath: "/tmp/never.mp4"))
    }
    #expect(error?.code == .processFailed)
    #expect(error?.message.contains("Invalid device") == true)
  }

  @Test func videoWithNoFileFailsOnStop() async throws {
    let runner = FakeProcessRunner { _, output in
      try Data("Recording started\n".utf8).write(to: output!)
      return FakeRunningProcess()
    }
    let recording = try await SimctlLifecycle(runner: runner).startVideo(
      on: Self.device, to: FileManager.default.temporaryDirectory.appending(path: "\(UUID()).mp4"))
    let error = await #expect(throws: CrampetError.self) { try await recording.stop() }
    #expect(error?.code == .processFailed)
  }

  // MARK: App logs

  @Test func readsTheAppsLogSinceAMoment() async throws {
    let since = try #require(Date(simctlTimestamp: "2026-10-03 12:44:16.000000+1000"))
    let runner = FakeProcessRunner { command in
      switch command.arguments[1] {
      case "appinfo": .init(stdout: Self.appInfo)
      default: .init(stdout: Self.logShow)
      }
    }
    let lines = try await SimctlLifecycle(runner: runner).appLogs(
      appID: Self.appID, on: Self.device, since: since)

    #expect(
      runner.xcrunArguments == [
        ["simctl", "appinfo", "U", Self.appID],
        [
          "simctl", "spawn", "U", "log", "show", "--style", "ndjson", "--info", "--start",
          "@\(Int(since.timeIntervalSince1970))", "--predicate", #"process == "SampleApp""#,
        ],
      ])
    // The line before `since` is dropped; the summary line isn't a log line.
    #expect(lines.map(\.message) == ["Will invalidate assertion", "Launched variant=baseline"])
    #expect(lines.map(\.level) == [.notice, .error])
    #expect(lines.map(\.isSystem) == [true, false])
    #expect(lines[1].subsystem == Self.appID)
    #expect(lines[1].category == "app")
  }

  @Test func logsOfAnAppThatIsntInstalledFail() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: "{\n}") }
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).appLogs(
        appID: "nope", on: Self.device, since: .now)
    }
    #expect(error?.message.contains("isn't installed") == true)
  }

  @Test func parsesSimctlTimestamps() throws {
    let log = try #require(Date(simctlTimestamp: "2026-10-03 12:44:16.158324+1000"))
    let crash = try #require(Date(simctlTimestamp: "2026-10-03 12:44:16.3111 +1000"))
    let utc = try #require(Date(simctlTimestamp: "2026-10-03 02:44:16.000-0500"))
    #expect(log.timeIntervalSince1970.rounded(.down) == 1_790_995_456)
    #expect(abs(crash.timeIntervalSince(log)) < 1)
    #expect(utc.timeIntervalSince1970 == 1_791_013_456)
    #expect(Date(simctlTimestamp: "yesterday") == nil)
  }

  // MARK: Crash reports

  @Test func findsTheAppsCrashesOnThisSimulator() async throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: "crashes-\(UUID())")
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    let write = { (name: String, contents: String) in
      try Data(contents.utf8).write(to: directory.appending(path: name))
    }
    try write("SampleApp-1.ips", Self.ips(device: "U", time: "2026-10-03 12:44:16.3111 +1000"))
    try write("SampleApp-2.ips", Self.ips(device: "OTHER", time: "2026-10-03 12:45:00.0 +1000"))
    try write("Other-3.ips", Self.ips(app: "com.example.other", device: "U"))
    try write("SampleApp-0.ips", Self.ips(device: "U", time: "2026-10-03 11:00:00.0 +1000"))
    try write("intelligencetasksd.ips", #"{"bug_type":"211"}"# + "\n{}")
    try write("notes.txt", "not a report")

    let since = try #require(Date(simctlTimestamp: "2026-10-03 12:00:00.0 +1000"))
    let lifecycle = SimctlLifecycle(runner: FakeProcessRunner(), crashReportsDirectory: directory)
    let reports = try await lifecycle.crashReports(
      appID: Self.appID, on: Self.device, since: since)

    let report = try #require(reports.first)
    #expect(reports.count == 1)
    #expect(report.file.lastPathComponent == "SampleApp-1.ips")
    #expect(report.exception == "EXC_BREAKPOINT (SIGTRAP)")
    #expect(report.reason == "SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings")
    #expect(
      report.frames == [
        "$ss17_assertionFailure (libswiftCore.dylib)", "? (SampleApp.debug.dylib)",
        "-[UIView _addSubview:] (UIKitCore)",
      ])
    // One already written comes back without waiting for it.
    let clock = ContinuousClock()
    let start = clock.now
    #expect(
      try await lifecycle.crashReport(appID: Self.appID, on: Self.device, since: since) == report)
    #expect(clock.now - start < .seconds(1))
  }

  @Test func withoutARuntimeMessageTheReasonIsTheTermination() throws {
    let data = Data(Self.ips(device: "U", asi: false).utf8)
    let parsed = try #require(IPSReport(data, file: URL(filePath: "/tmp/x.ips")))
    #expect(parsed.device == DeviceID("U"))
    #expect(parsed.report.reason == "Trace/BPT trap: 5")
  }

  // MARK: Fixtures

  static let appInfo = """
    {
        ApplicationType = User;
        CFBundleExecutable = SampleApp;
        CFBundleIdentifier = "dev.crampet.fixtures.sampleapp";
    }
    """

  static let logShow = """
    {"eventType":"logEvent","timestamp":"2026-10-03 12:44:10.000000+1000","messageType":"Default",\
    "subsystem":"com.apple.UIKit","category":"","eventMessage":"Too early","processID":1}
    {"eventType":"activityCreateEvent","timestamp":"2026-10-03 12:44:17.000000+1000",\
    "messageType":"","subsystem":"","category":"","eventMessage":"activity","processID":1}
    {"eventType":"logEvent","timestamp":"2026-10-03 12:44:17.158324+1000","messageType":"Default",\
    "subsystem":"com.apple.UIKit","category":"BackgroundTask",\
    "eventMessage":"Will invalidate assertion","processID":1}
    {"eventType":"logEvent","timestamp":"2026-10-03 12:44:18.000000+1000","messageType":"Error",\
    "subsystem":"dev.crampet.fixtures.sampleapp","category":"app",\
    "eventMessage":"Launched variant=baseline","processID":1}
    {"count":4,"finished":1}
    """

  /// A trimmed `.ips` report, shaped like the ones the simulator writes.
  static func ips(
    app: String = appID, device: String, time: String = "2026-10-03 12:44:16.3111 +1000",
    asi: Bool = true
  ) -> String {
    let asiJSON =
      asi
      ? #","asi":{"libswiftCore.dylib":["SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings"]}"#
      : ""
    return """
      {"app_name":"SampleApp","timestamp":"\(time)","bug_type":"309","bundleID":"\(app)"}
      {"captureTime":"\(time)","coalitionName":"com.apple.CoreSimulator.SimDevice.\(device)",\
      "exception":{"type":"EXC_BREAKPOINT","signal":"SIGTRAP"},\
      "termination":{"indicator":"Trace/BPT trap: 5"}\(asiJSON),"faultingThread":0,\
      "threads":[{"frames":[{"symbol":"$ss17_assertionFailure","imageIndex":0},\
      {"imageIndex":1},{"symbol":"-[UIView _addSubview:]","imageIndex":2}]}],\
      "usedImages":[{"name":"libswiftCore.dylib"},{"name":"SampleApp.debug.dylib"},\
      {"name":"UIKitCore"}]}
      """
  }
}
