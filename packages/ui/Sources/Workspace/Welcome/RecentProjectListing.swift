import CrampetProjects

/// The projects this Mac has opened, which the app lists in Welcome. `Engine` conforms.
public protocol RecentProjectListing: Sendable {
  /// Most recent first; those whose folder is gone are left out.
  func recentProjects() async -> [KnownProject]
}
