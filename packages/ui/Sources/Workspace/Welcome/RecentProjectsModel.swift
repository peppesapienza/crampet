import CrampetProjects
import Foundation
import Observation

/// The projects Welcome lists to open again.
@MainActor @Observable
public final class RecentProjectsModel {
  public private(set) var projects: [KnownProject] = []

  private let recents: any RecentProjectListing

  public init(recents: some RecentProjectListing) {
    self.recents = recents
  }

  public func load() async {
    projects = await recents.recentProjects()
  }
}

extension KnownProject {
  public var name: String { root.lastPathComponent }
}
