import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetProjects

struct ProjectInspectorTests {
  static let app = XcodeApp(target: "App", bundleID: "com.example.app", configuration: "Debug")

  @Test func nativeAppAtTheRoot() async throws {
    let root = try folder(["App.xcodeproj/", "App/ContentView.swift", "App/Assets.xcassets/"])
    let reader = FakeXcodeReader(
      schemes: ["App.xcodeproj": ["App", "AppKitTools"]],
      apps: ["App": [Self.app]])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(descriptor.kind == .iosNative)
    #expect(descriptor.supported)
    #expect(
      descriptor.targets == [
        .ios(
          .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app"))
      ])
    #expect(
      descriptor.evidence == [
        "found `App.xcodeproj`",
        "scheme `App` builds `App` (com.example.app, Debug)",
        "scheme `AppKitTools` builds no iOS app",
      ])
    try descriptor.checkSupported()
  }

  @Test func everyAppOfEverySchemeIsATarget() async throws {
    let root = try folder(["App.xcodeproj/"])
    let reader = FakeXcodeReader(
      schemes: ["App.xcodeproj": ["App", "App Staging"]],
      apps: [
        "App": [Self.app],
        "App Staging": [
          XcodeApp(target: "App", bundleID: "com.example.app.staging", configuration: "Staging")
        ],
      ])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(
      descriptor.targets == [
        .ios(
          .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")),
        .ios(
          .init(
            container: .project("App.xcodeproj"), scheme: "App Staging", configuration: "Staging",
            bundleID: "com.example.app.staging")),
      ])
    #expect(descriptor.targets.map(\.platform) == [.ios, .ios])
  }

  @Test func workspacesWinOverTheirProjects() async throws {
    // CocoaPods: the app's workspace, its project, and the Pods project, which is skipped.
    let root = try folder([
      "ios/App.xcworkspace/", "ios/App.xcodeproj/", "ios/Pods/Pods.xcodeproj/",
    ])
    let reader = FakeXcodeReader(
      schemes: ["ios/App.xcworkspace": ["App"]],
      apps: ["App": [Self.app]])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(reader.containers == [.workspace("ios/App.xcworkspace")])
    #expect(
      descriptor.targets == [
        .ios(
          .init(
            container: .workspace("ios/App.xcworkspace"), scheme: "App",
            bundleID: "com.example.app"))
      ])
    #expect(
      descriptor.evidence == [
        "found `ios/App.xcworkspace`", "found `ios/App.xcodeproj`",
        "`ios/App.xcodeproj` is read through `ios/App.xcworkspace`",
        "scheme `App` builds `App` (com.example.app, Debug)",
      ])
  }

  @Test func looksTwoFoldersDownNearestFirst() async throws {
    let root = try folder([
      "apps/ios/Deep.xcodeproj/", "Root.xcodeproj/", "ios/Mid.xcodeproj/", "App.iOS/Dot.xcodeproj/",
      "a/b/c/TooDeep.xcodeproj/", "node_modules/lib/Lib.xcodeproj/", ".hidden/Hidden.xcodeproj/",
      "Root.xcodeproj/project.xcworkspace/",
    ])
    let reader = FakeXcodeReader()

    _ = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(
      reader.containers == [
        .project("Root.xcodeproj"), .project("App.iOS/Dot.xcodeproj"),
        .project("ios/Mid.xcodeproj"), .project("apps/ios/Deep.xcodeproj"),
      ])
  }

  @Test func aWorkspaceElsewhereDoesNotHideTheApp() async throws {
    let root = try folder(["App.xcodeproj/", "Tools/Tools.xcworkspace/"])
    let reader = FakeXcodeReader(
      schemes: ["App.xcodeproj": ["App"], "Tools/Tools.xcworkspace": ["Lint"]],
      apps: ["App": [Self.app]])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(
      reader.containers == [.workspace("Tools/Tools.xcworkspace"), .project("App.xcodeproj")])
    #expect(
      descriptor.targets == [
        .ios(
          .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app"))
      ])
  }

  @Test func theSameAppInTwoWorkspacesIsOneTarget() async throws {
    let root = try folder(["App.xcworkspace/", "App-Dev.xcworkspace/", "App.xcodeproj/"])
    let reader = FakeXcodeReader(
      schemes: ["App.xcworkspace": ["App"], "App-Dev.xcworkspace": ["App", "Dev"]],
      apps: [
        "App": [Self.app],
        "Dev": [XcodeApp(target: "App", bundleID: "com.example.app.dev", configuration: "Debug")],
      ])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(
      descriptor.targets == [
        .ios(
          .init(
            container: .workspace("App-Dev.xcworkspace"), scheme: "App",
            bundleID: "com.example.app")),
        .ios(
          .init(
            container: .workspace("App-Dev.xcworkspace"), scheme: "Dev",
            bundleID: "com.example.app.dev")),
      ])
    #expect(
      descriptor.evidence.contains(
        "scheme `App` in `App.xcworkspace` builds the same app as in `App-Dev.xcworkspace`"))
  }

  @Test func slowSchemesTimeOut() async throws {
    let root = try folder(["App.xcodeproj/"])
    let reader = FakeXcodeReader(schemes: ["App.xcodeproj": ["App"]], delay: .seconds(30))

    let error = await #expect(throws: CrampetError.self) {
      try await ProjectInspector(xcode: reader, timeLimit: .milliseconds(50)).inspect(root)
    }
    #expect(error?.code == .timeout)
  }

  @Test func anIOSProjectWithoutAppsIsNotTestable() async throws {
    let root = try folder(["Kit.xcodeproj/"])
    let reader = FakeXcodeReader(schemes: ["Kit.xcodeproj": ["Kit"]])

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(descriptor.kind == .iosNative)
    #expect(descriptor.targets.isEmpty)
    let error = #expect(throws: CrampetError.self) { try descriptor.checkSupported() }
    #expect(error?.code == .projectUnsupported)
    #expect(error?.message == "No scheme builds an iOS app")
  }

  @Test func readerErrorsPassThrough() async throws {
    let root = try folder(["App.xcodeproj/"])
    let reader = FakeXcodeReader(
      error: CrampetError(code: .toolchainMissing, message: "no Xcode"))

    let error = await #expect(throws: CrampetError.self) {
      try await ProjectInspector(xcode: reader).inspect(root)
    }
    #expect(error?.code == .toolchainMissing)
  }

  @Test func aFileIsNotAProject() async throws {
    let file = try folder(["notes.txt"]).appending(path: "notes.txt")
    let error = await #expect(throws: CrampetError.self) {
      try await ProjectInspector(xcode: FakeXcodeReader()).inspect(file)
    }
    #expect(error?.code == .invalidArguments)
  }

  struct Stack: Sendable, CustomTestStringConvertible {
    let files: [String: String]
    let kind: ProjectKind
    let evidence: String
    let message: String

    var testDescription: String { "\(kind)" }
  }

  static let stacks = [
    Stack(
      files: [
        "package.json": #"{ "dependencies": { "react": "19.0.0", "react-native": "0.80.0" } }"#,
        "ios/App.xcworkspace/": "", "android/build.gradle": "",
      ],
      kind: .reactNative, evidence: "`package.json` depends on react-native",
      message: "This is a React Native project, which Crampet doesn't support yet"),
    Stack(
      files: [
        "package.json": #"{ "dependencies": { "expo": "54.0.0", "react-native": "0.80.0" } }"#
      ],
      kind: .expo, evidence: "`package.json` depends on expo",
      message: "This is an Expo project, which Crampet doesn't support yet"),
    Stack(
      files: [
        "pubspec.yaml": "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
        "ios/Runner.xcworkspace/": "",
      ],
      kind: .flutter, evidence: "`pubspec.yaml` depends on the Flutter SDK",
      message: "This is a Flutter project, which Crampet doesn't support yet"),
    Stack(
      files: ["settings.gradle.kts": "", "app/build.gradle.kts": ""],
      kind: .androidNative, evidence: "found `settings.gradle.kts`",
      message: "This is an Android project, which Crampet doesn't support yet"),
    Stack(
      files: [
        "package.json": #"{ "devDependencies": { "@capacitor/ios": "7.0.0" } }"#,
        "ios/App/App.xcworkspace/": "",
      ],
      kind: .web,
      evidence: "`package.json` depends on @capacitor/ios, so it's a web app in a native shell",
      message: "This is a web project, which Crampet doesn't support"),
    Stack(
      files: ["package.json": #"{ "dependencies": { "next": "16.0.0" } }"#],
      kind: .web, evidence: "found `package.json` and no mobile app",
      message: "This is a web project, which Crampet doesn't support"),
    Stack(
      files: ["Package.swift": "", "Sources/Kit/Kit.swift": ""],
      kind: .unknown,
      evidence: "a Swift package alone builds no iOS app: it needs an Xcode project",
      message: "No Xcode project or workspace found"),
    Stack(
      files: ["README.md": ""], kind: .unknown, evidence: "",
      message: "No Xcode project or workspace found"),
  ]

  @Test(arguments: stacks)
  func unsupportedStacksAreReported(_ stack: Stack) async throws {
    let root = try folder(stack.files)
    let reader = FakeXcodeReader()

    let descriptor = try await ProjectInspector(xcode: reader).inspect(root)

    #expect(descriptor.kind == stack.kind)
    #expect(!descriptor.supported)
    #expect(descriptor.targets.isEmpty)
    #expect(reader.containers.isEmpty)
    if !stack.evidence.isEmpty {
      #expect(descriptor.evidence.contains(stack.evidence))
    }
    let error = #expect(throws: CrampetError.self) { try descriptor.checkSupported() }
    #expect(error?.code == .projectUnsupported)
    #expect(error?.message == stack.message)
    #expect(error?.hint != nil)
  }

  @Test func anInvalidPackageJSONDoesNotHideTheApp() async throws {
    let root = try folder(["package.json": "{ not json", "App.xcodeproj/": ""])
    let descriptor = try await ProjectInspector(xcode: FakeXcodeReader()).inspect(root)

    #expect(descriptor.kind == .iosNative)
    #expect(descriptor.evidence.contains("`package.json` isn't valid JSON"))
  }
}

// MARK: - Support

/// A fresh temporary folder with `paths` in it: a path ending in `/` is a folder.
private func folder(_ paths: [String]) throws -> URL {
  try folder(Dictionary(uniqueKeysWithValues: paths.map { ($0, "") }))
}

/// A fresh temporary folder with `files` (path → contents) in it: a path ending in `/` is a folder.
private func folder(_ files: [String: String]) throws -> URL {
  let root = FileManager.default.temporaryDirectory.appending(
    path: "crampet-inspector-\(UUID())", directoryHint: .isDirectory)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
  for (path, contents) in files {
    let url = root.appending(path: path)
    if path.hasSuffix("/") {
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    } else {
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(contents.utf8).write(to: url)
    }
  }
  return root
}

/// Answers from fixed tables and records the containers it was asked about.
private final class FakeXcodeReader: XcodeProjectReader {
  let schemes: [String: [String]]
  let apps: [String: [XcodeApp]]
  let error: CrampetError?
  /// How long each answer takes.
  let delay: Duration
  private let asked = Mutex<[ProjectConfig.IOSTarget.Container]>([])

  init(
    schemes: [String: [String]] = [:], apps: [String: [XcodeApp]] = [:],
    error: CrampetError? = nil, delay: Duration = .zero
  ) {
    self.schemes = schemes
    self.apps = apps
    self.error = error
    self.delay = delay
  }

  var containers: [ProjectConfig.IOSTarget.Container] { asked.withLock { $0 } }

  func schemes(in container: ProjectConfig.IOSTarget.Container, root: URL) async throws
    -> [String]
  {
    asked.withLock { $0.append(container) }
    try await Task.sleep(for: delay)
    if let error { throw error }
    return schemes[container.path] ?? []
  }

  func apps(of scheme: String, in container: ProjectConfig.IOSTarget.Container, root: URL)
    async throws -> [XcodeApp]
  {
    apps[scheme] ?? []
  }
}
