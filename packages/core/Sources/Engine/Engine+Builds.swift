import CrampetPrimitives
import CrampetProjects

extension Engine {
  /// Builds the app `project` names for `platform` from the checkout's sources: the platform's
  /// incremental build (D47) unless `force`, which builds from clean.
  ///
  /// - Throws: `INVALID_ARGS` when the checkout's folder no longer holds `.crampet`;
  ///   `UNSUPPORTED` when `crampet.yaml` has no target for `platform`; `BUILD_FAILED` with the
  ///   build log's path in the hint; `TOOLCHAIN_MISSING` without the platform's tools.
  @concurrent
  public nonisolated func build(_ project: Project, platform: Platform, force: Bool) async throws
    -> Build
  {
    try project.folder.checkExists()
    let target = try project.config.targets.target(for: platform)
    return try await adapters.on(platform).builds.build(
      target, of: project.id, at: project.root, force: force)
  }
}
