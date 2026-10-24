import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

/// A Mac with canned answers for everything Welcome asks of Engine.
private struct FakeServices: ProjectInitializing, RecentProjectListing, Doctoring {
  var descriptor: Result<ProjectDescriptor, CrampetError> = .success(.sample)
  var created: Result<Project, CrampetError> = .success(.sample)
  var recent: [KnownProject] = []
  var report = DoctorReport(checks: [])

  func inspect(at root: URL) async throws -> ProjectDescriptor { try descriptor.get() }

  func initProject(at root: URL, target: AppTarget, device model: String?) async throws -> Project {
    try created.get()
  }

  func recentProjects() async -> [KnownProject] { recent }
  func doctor(onCheck: @escaping @Sendable (DoctorReport.Check) -> Void) async -> DoctorReport {
    report.checks.forEach(onCheck)
    return report
  }
}

extension ProjectConfig.IOSTarget {
  fileprivate static func app(_ scheme: String) -> Self {
    Self(container: .project("App.xcodeproj"), scheme: scheme, bundleID: "com.example.\(scheme)")
  }
}

extension ProjectDescriptor {
  fileprivate static let sample = ProjectDescriptor(
    kind: .iosNative, evidence: ["found App.xcodeproj"],
    targets: [.ios(.app("One")), .ios(.app("Two"))])
}

extension Project {
  fileprivate static let sample = Project(
    root: URL(filePath: "/work/app", directoryHint: .isDirectory),
    config: try! ProjectConfig(id: "P", targets: .init(ios: .app("One"))))
}

/// A fake that records what `initProject` was asked.
private actor RecordingInit: ProjectInitializing {
  private(set) var requests: [AppTarget] = []

  func inspect(at root: URL) async throws -> ProjectDescriptor { .sample }

  func initProject(at root: URL, target: AppTarget, device model: String?) async throws -> Project {
    requests.append(target)
    return .sample
  }
}

@MainActor
struct InitProjectModelTests {
  let folder = URL(filePath: "/work/app", directoryHint: .isDirectory)

  @Test func inspectingShowsWhatTheFolderHolds() async {
    let model = InitProjectModel(folder: folder, projects: FakeServices())
    #expect(model.descriptor == nil)

    await model.inspect()

    #expect(model.descriptor == .sample)
    #expect(model.canCreate)
    #expect(model.selectedTarget == ProjectDescriptor.sample.targets.first)
  }

  @Test func createsTheSelectedApp() async {
    let projects = RecordingInit()
    let model = InitProjectModel(folder: folder, projects: projects)
    await model.inspect()
    model.selectedTarget = ProjectDescriptor.sample.targets[1]

    let checkout = await model.create()

    #expect(await projects.requests == [ProjectDescriptor.sample.targets[1]])
    #expect(checkout == CheckoutReference(.sample))
    #expect(model.phase == .ready)
  }

  @Test func anUnsupportedFolderCantBeSetUp() async {
    let descriptor = ProjectDescriptor(kind: .flutter, evidence: ["pubspec.yaml"])
    let model = InitProjectModel(
      folder: folder, projects: FakeServices(descriptor: .success(descriptor)))

    await model.inspect()

    #expect(model.unsupported?.code == .projectUnsupported)
    #expect(!model.canCreate)
  }

  @Test func inspectionFailureHasNothingToChooseFrom() async {
    let error = CrampetError(code: .timeout, message: "xcodebuild took too long")
    let model = InitProjectModel(
      folder: folder, projects: FakeServices(descriptor: .failure(error)))

    await model.inspect()

    #expect(model.failure == error)
    #expect(model.descriptor == nil)
    #expect(!model.canCreate)
  }

  @Test func aFailedCreationKeepsTheChoice() async {
    let error = CrampetError(code: .invalidArguments, message: "Already a project")
    let model = InitProjectModel(folder: folder, projects: FakeServices(created: .failure(error)))
    await model.inspect()

    let checkout = await model.create()

    #expect(checkout == nil)
    #expect(model.failure == error)
    #expect(model.descriptor == .sample)
    #expect(model.canCreate)
  }

  @Test func creatingBeforeInspectingDoesNothing() async {
    let projects = RecordingInit()
    let model = InitProjectModel(folder: folder, projects: projects)

    #expect(await model.create() == nil)
    #expect(await projects.requests.isEmpty)
  }
}

@MainActor
struct WelcomeModelTests {
  @Test func listsTheRecentProjects() async {
    let known = KnownProject(
      id: "P", root: URL(filePath: "/work/app", directoryHint: .isDirectory), seenAt: .now)
    let model = RecentProjectsModel(recents: FakeServices(recent: [known]))

    await model.load()

    #expect(model.projects == [known])
    #expect(known.name == "app")
  }

  @Test func theDoctorKeepsItsReport() async {
    let failing = DoctorReport(checks: [
      .init(item: .xcode, status: .failed, summary: "No Xcode", hint: "Install Xcode")
    ])
    let model = DoctorModel(doctor: FakeServices(report: failing))
    #expect(model.report == nil)

    await model.checkIfNeeded()

    #expect(model.report == failing)
    #expect(model.report?.canRun == false)
  }

  @Test func theDoctorShowsEachCheckAsItFinishes() async {
    let xcode = DoctorReport.Check(item: .xcode, status: .passed, summary: "Xcode 27.0")
    let (gate, release) = AsyncStream.makeStream(of: Void.self)
    let model = DoctorModel(doctor: GatedDoctor(first: xcode, gate: gate))

    let checking = Task { await model.recheck() }
    while model.finished.isEmpty { await Task.yield() }

    #expect(model.isChecking)
    #expect(model.report == nil)
    #expect(model.finished == [.xcode: xcode])

    release.yield()
    await checking.value

    #expect(!model.isChecking)
    #expect(model.report == DoctorReport(checks: [xcode]))
  }
}

/// Reports one check, then waits to be let go before the rest.
private struct GatedDoctor: Doctoring {
  let first: DoctorReport.Check
  let gate: AsyncStream<Void>

  func doctor(onCheck: @escaping @Sendable (DoctorReport.Check) -> Void) async -> DoctorReport {
    onCheck(first)
    for await _ in gate { break }
    return DoctorReport(checks: [first])
  }
}
