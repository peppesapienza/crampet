import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetExecution
@testable import CrampetPersistence

struct SessionStoreTests {
  static let project: ProjectID = "6F1C2B0E-4D7A-4B8E-9C3D-2A5F7E8B1D40"
  static let session = SessionID(
    rawValue: UUID(uuidString: "0B9E4C1A-7F2D-4E3B-8A6C-5D1F9E2B7A30")!)

  @Test func keepsSessionsByProjectUnderTheStore() {
    let store = SessionStore(
      location: URL(filePath: "/support/Crampet", directoryHint: .isDirectory))
    let folder = store.folder(for: Self.session, of: Self.project)

    #expect(
      folder.url.path()
        == "/support/Crampet/projects/\(Self.project)/sessions/\(Self.session)/")
    #expect(folder.events.lastPathComponent == "events.ndjson")
    #expect(folder.artifacts == folder.url.appending(path: "artifacts/"))
  }

  @Test func anArtifactsDirectoryHoldsSessionsDirectly() {
    let store = SessionStore(redirectedTo: URL(filePath: "/ci/out", directoryHint: .isDirectory))

    #expect(
      store.folder(for: Self.session, of: Self.project).url.path() == "/ci/out/\(Self.session)/")
  }

  /// The fixture's flow, failing its last step with every step's screenshot taken and the app
  /// crashed: every kind of evidence, named and laid out by D30.
  @Test func writesARunsEvidenceInTheD30Layout() async throws {
    try await withTemporaryFolder { location in
      let crash = location.appending(path: "SampleApp-2026-10-14-091203.ips")
      try Data("{\"bug_type\":\"309\"}".utf8).write(to: crash)
      let result = Self.fixtureRun(crash: crash)
      let folder = SessionStore(location: location).folder(for: Self.session, of: Self.project)

      try folder.write(result.evidenceFiles)

      let flow = "auth.sign-in-open-settings"
      let steps = (1...6).flatMap {
        ["\(flow)/00\($0)-s\($0).png", "\(flow)/00\($0)-s\($0).snapshot.json"]
      }
      #expect(
        folder.artifacts.filePaths
          == (steps + [
            "\(flow)/crash.ips", "\(flow)/divergence.png", "\(flow)/divergence.snapshot.json",
          ]).sorted())
      let snapshotDecoder = JSONDecoder()
      snapshotDecoder.dateDecodingStrategy = .iso8601
      let s3 = folder.artifacts.appending(path: "\(flow)/003-s3.snapshot.json")
      #expect(
        try snapshotDecoder.decode(Snapshot.self, from: Data(contentsOf: s3))
          == result.steps[2].snapshot)
      #expect(
        try Data(contentsOf: folder.artifacts.appending(path: "\(flow)/divergence.png"))
          == Self.png("s6"))
      #expect(
        try Data(contentsOf: folder.artifacts.appending(path: "\(flow)/crash.ips"))
          == Data(contentsOf: crash))
    }
  }

  @Test func listsAndReadsBackTheEvidence() async throws {
    try await withTemporaryFolder { location in
      let crash = location.appending(path: "a.ips")
      try Data("{}".utf8).write(to: crash)
      let result = Self.fixtureRun(crash: crash)
      let folder = SessionStore(location: location).folder(for: Self.session, of: Self.project)
      #expect(try folder.artifactFiles().isEmpty)

      try folder.write(result.evidenceFiles)
      try Data("log".utf8).write(to: folder.artifacts.appending(path: "driver.log"))

      let files = try folder.artifactFiles()
      #expect(files.map(\.path) == (folder.artifacts.filePaths))
      #expect(files.first { $0.path == "driver.log" }?.bytes == 3)
      let s3 = folder.artifacts.appending(path: "auth.sign-in-open-settings/003-s3.snapshot.json")
      #expect(try SessionFolder.snapshot(at: s3) == result.steps[2].snapshot)
      await expectCode(.storageFailed) {
        try SessionFolder.snapshot(at: folder.artifacts.appending(path: "driver.log"))
      }
    }
  }

  @Test func aFolderOfEvidenceThatDoesntReadIsAnError() async throws {
    try await withTemporaryFolder { location in
      let folder = SessionStore(location: location).folder(for: Self.session, of: Self.project)
      let locked = folder.artifacts.appending(path: "auth.login")
      try FileManager.default.createDirectory(at: locked, withIntermediateDirectories: true)
      try Data("{}".utf8).write(to: locked.appending(path: "001-s1.snapshot.json"))
      try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: locked.path)
      defer {
        try? FileManager.default.setAttributes(
          [.posixPermissions: 0o755], ofItemAtPath: locked.path)
      }

      await expectCode(.storageFailed) { try folder.artifactFiles() }
    }
  }

  @Test func writingAgainReplacesTheEvidence() async throws {
    try await withTemporaryFolder { location in
      let crash = location.appending(path: "a.ips")
      try Data("first".utf8).write(to: crash)
      let folder = SessionStore(location: location).folder(for: Self.session, of: Self.project)
      try folder.write(Self.fixtureRun(crash: crash).evidenceFiles)

      try Data("second".utf8).write(to: crash)
      try folder.write(Self.fixtureRun(crash: crash).evidenceFiles)

      let copied = folder.artifacts.appending(path: "auth.sign-in-open-settings/crash.ips")
      #expect(try String(contentsOf: copied, encoding: .utf8) == "second")
    }
  }

  @Test(arguments: ["../escape.png", "/abs.png", "a//b.png", "a/./b.png", ""])
  func refusesAPathOutsideTheArtifacts(_ path: String) async throws {
    try await withTemporaryFolder { location in
      let folder = SessionStore(location: location).folder(for: Self.session, of: Self.project)
      await expectCode(.invalidArguments) {
        try folder.write([EvidenceFile(path: path, contents: .png(Data()))])
      }
      #expect(location.filePaths.isEmpty)
    }
  }

  static func fixtureRun(crash: URL) -> RunResult {
    let flow: FlowID = "auth.sign-in-open-settings"
    let error = CrampetError(code: .appNotRunning, message: "The app isn't running")
    let steps = (1...6).map { number in
      StepResult(
        path: StepPath([Step.ID(rawValue: "s\(number)")]), flowID: flow,
        status: number == 6 ? .failed : .passed, duration: .milliseconds(300), warnings: [],
        error: number == 6 ? error : nil, snapshot: screen("s\(number)"),
        screenshot: png("s\(number)"))
    }
    return RunResult(
      flowID: flow, status: .failed, duration: .seconds(4), steps: steps,
      divergence: Divergence(
        path: StepPath(["s6"]), flowID: flow, intent: "Settings is shown for the signed-in user",
        error: error, snapshot: screen("s6"), screenshot: png("s6"), appState: .notRunning,
        crash: CrashReport(
          file: crash, appID: "dev.crampet.SampleApp",
          date: Date(timeIntervalSinceReferenceDate: 813_661_923), exception: "EXC_BREAKPOINT",
          reason: "Trace/BPT trap: 5", frames: [])))
  }

  /// A one-element screen named `name`.
  static func screen(_ name: String) -> Snapshot {
    let frame = Rect(x: 0, y: 0, width: 402, height: 874)
    return Snapshot(
      generation: 1, appID: "dev.crampet.SampleApp",
      root: ElementNode(
        ref: ElementRef(1), role: .application, nativeType: "Application", frame: frame,
        children: [
          ElementNode(
            ref: ElementRef(2), role: .staticText, nativeType: "StaticText", identifier: name,
            label: "Screen \(name)", frame: Rect(x: 20, y: 100, width: 200, height: 22))
        ]),
      system: [], screen: Size(width: 402, height: 874),
      takenAt: Date(timeIntervalSinceReferenceDate: 813_661_920))
  }

  /// Stand-in bytes for the screenshot of `name`.
  static func png(_ name: String) -> Data { Data("PNG \(name)".utf8) }
}
