import CrampetWorkspace
import SwiftUI

extension Route {
  var title: LocalizedStringKey {
    switch self {
    case .overview: "Overview"
    case .author: "Author"
    case .flows: "Flows"
    case .runs: "Runs"
    case .healInbox: "Heal Inbox"
    case .environments: "Environments"
    case .agents: "Agents"
    case .session: "Session"
    }
  }

  var systemImage: String {
    switch self {
    case .overview: "square.grid.2x2"
    case .author: "sparkles.rectangle.stack"
    case .flows: "point.3.connected.trianglepath.dotted"
    case .runs: "play.circle"
    case .healInbox: "bandage"
    case .environments: "slider.horizontal.3"
    case .agents: "sparkles"
    case .session: "record.circle"
    }
  }
}

extension ProjectWindowModel.AgentPage {
  var title: LocalizedStringKey {
    switch self {
    case .claudeCode: "Claude Code"
    }
  }
}
