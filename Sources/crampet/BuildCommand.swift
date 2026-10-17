import ArgumentParser
import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation

/// `crampet build`: builds the app under test as a run would (D47).
struct BuildCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "build",
    abstract: "Build the app under test for the simulator.",
    discussion: """
      Xcode's incremental build decides what to rebuild, in a DerivedData Crampet keeps per \
      checkout, so a build with nothing to do takes about a second. The fingerprint is a hash \
      of the built app: it changes only when the app does, and a run records it.
      """)

  @Option(name: .long, help: "The platform whose target crampet.yaml names.")
  var platform = Platform.ios

  @Flag(name: .long, help: "Build from clean: delete this checkout's build output first.")
  var force = false

  @OptionGroup var project: ProjectOption

  func run() async throws {
    let engine = Engine()
    let opened = try await project.open(with: engine)
    print("Building\(force ? " from clean" : "")…")
    let clock = ContinuousClock()
    let start = clock.now
    let build = try await engine.build(opened, platform: platform, force: force)
    let duration = (clock.now - start).formatted(
      .units(allowed: [.minutes, .seconds], width: .abbreviated, fractionalPart: .show(length: 1)))
    print(
      """
      Built \(build.target) in \(duration)
        app          \(build.artifact.path(percentEncoded: false))
        fingerprint  \(build.fingerprint)
      """)
  }
}

extension Platform: ExpressibleByArgument {}
