import CrampetPrimitives
import Foundation

/// Works out what a project folder holds (docs/03-domain-model.md, Projects): the kind of app,
/// from the files at its root and the Xcode projects and workspaces near it, and for a native iOS
/// app the schemes that build it, from `XcodeProjectReader`.
///
/// Cross-platform stacks win over the Xcode projects they generate, so a React Native app's
/// `ios/App.xcworkspace` makes it `reactNative`, not `iosNative`. Unsupported kinds are reported in
/// the descriptor, not thrown.
public struct ProjectInspector: Sendable {
  /// Every scheme costs an `xcodebuild` call of a few seconds, and the first may resolve Swift
  /// packages; ten minutes covers a large workspace.
  public static let defaultTimeLimit: Duration = .seconds(600)

  let xcode: any XcodeProjectReader
  /// How long inspecting may take in all.
  let timeLimit: Duration

  public init(xcode: some XcodeProjectReader, timeLimit: Duration = defaultTimeLimit) {
    self.xcode = xcode
    self.timeLimit = timeLimit
  }

  /// - Throws: `INVALID_ARGS` when `root` isn't a folder, `TIMEOUT` when asking about the schemes
  ///   takes longer than `timeLimit`, and what `XcodeProjectReader` throws.
  public func inspect(_ root: URL) async throws -> ProjectDescriptor {
    let files = try ProjectFiles(root: root)
    let found = files.descriptor
    guard found.kind == .iosNative else { return found }
    let first = try await withThrowingTaskGroup(of: ProjectDescriptor?.self) { group in
      group.addTask { try await readTargets(files.containers, root: root, found: found) }
      group.addTask {
        try await Task.sleep(for: timeLimit)
        return nil
      }
      // Leaving the group cancels the loser: a running `xcodebuild` is torn down.
      defer { group.cancelAll() }
      return try await group.next() ?? nil
    }
    guard let descriptor = first else {
      throw CrampetError(
        code: .timeout,
        message: """
          Reading the schemes of `\(root.path(percentEncoded: false))` took longer than \
          \(timeLimit)
          """,
        hint: "Check that `xcodebuild -list` answers quickly for the app's project or workspace.")
    }
    return descriptor
  }

  /// Asks about every scheme of every container. An app another container's scheme of the same
  /// name already builds (two workspaces holding the same project) is one target.
  private func readTargets(
    _ containers: [ProjectConfig.IOSTarget.Container], root: URL, found: ProjectDescriptor
  ) async throws -> ProjectDescriptor {
    var evidence = found.evidence
    var targets: [ProjectConfig.IOSTarget] = []
    for container in containers {
      let schemes = try await xcode.schemes(in: container, root: root)
      if schemes.isEmpty {
        evidence.append("`\(container.path)` has no schemes")
      }
      for scheme in schemes {
        let apps = try await xcode.apps(of: scheme, in: container, root: root)
        if apps.isEmpty {
          evidence.append("scheme `\(scheme)` builds no iOS app")
        }
        for app in apps {
          let target = ProjectConfig.IOSTarget(
            container: container, scheme: scheme, configuration: app.configuration,
            bundleID: app.bundleID)
          if let same = targets.first(where: { $0.builds(as: target) }) {
            evidence.append(
              """
              scheme `\(scheme)` in `\(container.path)` builds the same app as in \
              `\(same.container.path)`
              """)
            continue
          }
          evidence.append(
            "scheme `\(scheme)` builds `\(app.target)` (\(app.bundleID), \(app.configuration))")
          targets.append(target)
        }
      }
    }
    return ProjectDescriptor(
      kind: found.kind, evidence: evidence, targets: targets.map(AppTarget.ios))
  }
}

extension ProjectConfig.IOSTarget {
  /// Whether `other` builds the same app the same way, from whichever container.
  fileprivate func builds(as other: Self) -> Bool {
    scheme == other.scheme && configuration == other.configuration && bundleID == other.bundleID
  }
}

/// What a project folder holds, as far as telling its kind goes: the markers at its root, and the
/// Xcode projects and workspaces in it and up to two folders down (`ios/`, `apps/ios/`).
private struct ProjectFiles {
  /// Folders that hold dependencies or build products, never the app's own project.
  static let skipped: Set<String> = [
    "node_modules", "Pods", "Carthage", "DerivedData", "build", "vendor",
  ]
  static let depth = 2

  /// Paths relative to the root, nearest first, then by name.
  var projects: [String] = []
  /// Standalone workspaces (not the one inside every `.xcodeproj`), like `projects`.
  var workspaces: [String] = []
  /// The names of `package.json`'s dependencies and dev dependencies; `nil` without one.
  var packageDependencies: Set<String>?
  /// What reading the markers ran into (an invalid `package.json`), for the evidence.
  var notes: [String] = []
  /// `pubspec.yaml`'s text; `nil` without one.
  var pubspec: String?
  /// The first Gradle build file at the root.
  var gradleFile: String?
  var hasSwiftPackage = false

  init(root: URL) throws {
    var isDirectory: ObjCBool = false
    guard
      FileManager.default.fileExists(
        atPath: root.path(percentEncoded: false), isDirectory: &isDirectory),
      isDirectory.boolValue
    else {
      throw CrampetError(
        code: .invalidArguments, message: "`\(root.path(percentEncoded: false))` isn't a folder")
    }
    readMarkers(at: root)
    scan(root, prefix: "", depth: 0)
    let order: (String, String) -> Bool = {
      let (left, right) = ($0.split(separator: "/").count, $1.split(separator: "/").count)
      return left == right ? $0 < $1 : left < right
    }
    projects.sort(by: order)
    workspaces.sort(by: order)
  }

  /// The containers that hold the app's schemes: every workspace, and every project without a
  /// workspace in its folder (CocoaPods and multi-project apps build through the workspace next
  /// to the project).
  var containers: [ProjectConfig.IOSTarget.Container] {
    workspaces.map { .workspace($0) }
      + projects.filter { workspace(beside: $0) == nil }
      .map { .project($0) }
  }

  /// The first workspace in the same folder as `project`.
  func workspace(beside project: String) -> String? {
    workspaces.first { $0.folder == project.folder }
  }

  /// The kind and what it was told from; the targets come from `XcodeProjectReader`.
  var descriptor: ProjectDescriptor {
    var evidence = (workspaces + projects).map { "found `\($0)`" }
    if let gradleFile {
      evidence.append("found `\(gradleFile)`")
    }
    if hasSwiftPackage {
      evidence.append("found `Package.swift`")
    }
    evidence += notes

    let dependencies = packageDependencies ?? []
    let dependency: (String) -> String? = { name in
      dependencies.contains(name) ? "`package.json` depends on \(name)" : nil
    }
    if let pubspec, pubspec.isFlutter {
      return ProjectDescriptor(
        kind: .flutter, evidence: evidence + ["`pubspec.yaml` depends on the Flutter SDK"])
    }
    if let found = dependency("expo") {
      return ProjectDescriptor(kind: .expo, evidence: evidence + [found])
    }
    if let found = dependency("react-native") {
      return ProjectDescriptor(kind: .reactNative, evidence: evidence + [found])
    }
    if let found = ["@capacitor/core", "@capacitor/ios", "cordova-ios"].lazy.compactMap(dependency)
      .first
    {
      return ProjectDescriptor(
        kind: .web, evidence: evidence + [found + ", so it's a web app in a native shell"])
    }
    if !workspaces.isEmpty || !projects.isEmpty {
      for project in projects {
        if let workspace = workspace(beside: project) {
          evidence.append("`\(project)` is read through `\(workspace)`")
        }
      }
      return ProjectDescriptor(kind: .iosNative, evidence: evidence)
    }
    if gradleFile != nil {
      return ProjectDescriptor(kind: .androidNative, evidence: evidence)
    }
    if packageDependencies != nil {
      return ProjectDescriptor(
        kind: .web, evidence: evidence + ["found `package.json` and no mobile app"])
    }
    if hasSwiftPackage {
      evidence.append("a Swift package alone builds no iOS app: it needs an Xcode project")
    }
    return ProjectDescriptor(kind: .unknown, evidence: evidence)
  }

  private mutating func readMarkers(at root: URL) {
    let manager = FileManager.default
    let exists = { (name: String) in
      manager.fileExists(atPath: root.appending(path: name).path(percentEncoded: false))
    }
    if let data = try? Data(contentsOf: root.appending(path: "package.json")) {
      if let package = try? JSONDecoder().decode(PackageJSON.self, from: data) {
        packageDependencies = package.dependencyNames
      } else {
        packageDependencies = []
        notes.append("`package.json` isn't valid JSON")
      }
    }
    if let data = try? Data(contentsOf: root.appending(path: "pubspec.yaml")) {
      pubspec = String(decoding: data, as: UTF8.self)
    }
    gradleFile = ["settings.gradle.kts", "settings.gradle", "build.gradle.kts", "build.gradle"]
      .first(where: exists)
    hasSwiftPackage = exists("Package.swift")
  }

  private mutating func scan(_ folder: URL, prefix: String, depth: Int) {
    let entries =
      (try? FileManager.default.contentsOfDirectory(
        at: folder, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles]))
      ?? []
    var subfolders: [(URL, String)] = []
    for entry in entries.sorted(by: { $0.lastPathComponent < $1.lastPathComponent }) {
      guard (try? entry.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true else {
        continue
      }
      let name = entry.lastPathComponent
      let path = prefix + name
      switch entry.pathExtension {
      case "xcodeproj": projects.append(path)
      case "xcworkspace": workspaces.append(path)
      // Any other folder, dotted names (`App.iOS`) and bundles alike: the depth limit keeps it cheap.
      case _ where !Self.skipped.contains(name): subfolders.append((entry, path + "/"))
      default: break
      }
    }
    guard depth < Self.depth else { return }
    for (subfolder, path) in subfolders {
      scan(subfolder, prefix: path, depth: depth + 1)
    }
  }
}

/// The parts of `package.json` that tell a stack.
private struct PackageJSON: Decodable {
  let dependencies: [String: String]?
  let devDependencies: [String: String]?

  var dependencyNames: Set<String> {
    Set((dependencies ?? [:]).keys).union((devDependencies ?? [:]).keys)
  }
}

extension String {
  /// The folder of this relative path, `""` at the root: `ios` for `ios/App.xcodeproj`.
  fileprivate var folder: Substring {
    guard let slash = lastIndex(of: "/") else { return "" }
    return self[..<slash]
  }

  /// Whether this `pubspec.yaml` depends on the Flutter SDK (`flutter: { sdk: flutter }`).
  fileprivate var isFlutter: Bool {
    split(whereSeparator: \.isNewline).contains {
      $0.trimmingCharacters(in: .whitespaces) == "sdk: flutter"
    }
  }
}
