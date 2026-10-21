import ArgumentParser
import CrampetEngine
import CrampetProjects

/// `crampet inspect`: what kind of app a folder holds and which apps Crampet could test in it.
struct InspectCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "inspect",
    abstract: "Show what kind of app a folder holds and the apps its schemes build.",
    discussion: """
      Asks xcodebuild about every scheme, so it takes a few seconds. A project Crampet can't \
      test yet (React Native, Flutter, Android…) is reported, not an error.
      """)

  @OptionGroup var folder: FolderArgument

  func run() async throws {
    print(try await Engine().inspect(at: folder.url).report)
  }
}

extension ProjectDescriptor {
  /// The kind, the apps, and what the inspector saw.
  fileprivate var report: String {
    var lines = ["Kind: \(kind.title)"]
    do {
      try checkSupported()
    } catch {
      lines.append("Not supported: \(error.message)")
      if let hint = error.hint { lines.append("hint: \(hint)") }
    }
    if !targets.isEmpty {
      lines += ["", "Apps:"] + targets.map { "  \($0)" }
    }
    if !evidence.isEmpty {
      lines += ["", "Evidence:"] + evidence.map { "  " + $0 }
    }
    return lines.joined(separator: "\n")
  }
}

extension ProjectKind {
  fileprivate var title: String {
    switch self {
    case .iosNative: "native iOS app"
    case .reactNative: "React Native app"
    case .expo: "Expo app"
    case .flutter: "Flutter app"
    case .androidNative: "native Android app"
    case .web: "web app"
    case .unknown: "unknown"
    }
  }
}
