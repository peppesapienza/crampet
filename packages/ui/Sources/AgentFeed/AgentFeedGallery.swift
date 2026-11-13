import CrampetDesignSystem
import SwiftUI

/// Every agent feed component in one made-up session, to review them in both themes apart from
/// any screen.
public struct AgentFeedGallery: View {
  @State private var reply = ""

  private let planner = AgentIdentity("Planner", tint: .iris)
  private let worker = AgentIdentity("Worker", tint: .glacier)

  public init() {}

  public var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: Space.md) {
        Text("Open Settings").font(.headline).foregroundStyle(.ink)
        Spacer()
        StatusChip(Text("Needs your OK"), tone: .attention)
        ContextChip(Text("sonnet · $0.02"))
      }
      .padding(.horizontal, Space.xl)
      .padding(.vertical, Space.sm)
      HairlineDivider()
      Checklist(
        Text("Plan"),
        sections: [
          [.init("Open Settings", state: .done), .init("Turn on dark mode", state: .current)],
          [.init("Review", state: .pending), .init("Save", state: .pending)],
        ])
      HairlineDivider()
      Feed {
        UserMessage("Open Settings and turn on dark mode")
        AgentMessage(planner, detail: Text("opus")) {
          Text("Two steps. Which account should it sign in with?")
        }
        UserNote(Text("You answered “the test one” and approved the plan"))
        FeedMarker(Text("Explore"), detail: Text("00:12"))
        AgentMessage(worker, detail: Text("sonnet · turn 1")) {
          Text("I'm on Home. Settings is in the tab bar.")
          Trace {
            TraceDisclosure {
              TraceLine(
                Text("Worked for 9s").fontWeight(.medium), systemImage: "wrench.adjustable",
                detail: Text("4 actions · 1 blocked"))
            } content: {
              TraceLine(Text("Read the screen"), systemImage: "eye", detail: Text("14 elements"))
              TraceLine(
                Text("Tapped Settings"), systemImage: "hand.tap", detail: Text("#tab.settings"))
              TraceDisclosure {
                TraceLine(
                  Text("Couldn't tap Delete Account"), systemImage: "hand.tap",
                  detail: Text("needs your OK"), status: .failed)
              } content: {
                TraceDetail { Text("CONFIRMATION_REQUIRED: “Delete Account” is dangerous.") }
              }
              TraceLine(
                Text("Marked a step done"), systemImage: "checkmark.circle.fill",
                detail: Text("Open Settings"), tint: .pass)
            }
            TraceLine(Text("Turning on dark mode"), systemImage: "hand.tap", status: .running)
            TraceLine(Text("Review the walk"), systemImage: "film", status: .pending)
            TraceLine(
              Text("Skipped the review pass"), systemImage: "exclamationmark.triangle",
              status: .warning)
          }
        }
        ReviewCard(Text("The Worker needs your OK"), systemImage: "checkmark.shield") {
          Text("May I tap Delete Account?")
        } actions: {
          Button("Allow Once", systemImage: "checkmark.shield") {}.buttonStyle(.crampet(.primary))
        }
        ReviewCard(Text("Saved"), systemImage: "checkmark.circle", tone: .pass) {
          Text("settings/dark-mode.flow.yaml").font(.code)
        }
      } composer: {
        FeedComposer(text: $reply, prompt: Text("Reply to the Worker…")) {
          Text("Or allow it above")
        } actions: {
          ContextChip(Text("sonnet · $0.02"))
          Button("Send") {}.buttonStyle(.crampet(.secondary))
          StopButton {}
        }
      }
    }
    .background(.canvas)
  }
}

#Preview("Agent feed, light") {
  AgentFeedGallery().frame(width: 760, height: 900).preferredColorScheme(.light)
}

#Preview("Agent feed, dark") {
  AgentFeedGallery().frame(width: 760, height: 900).preferredColorScheme(.dark)
}
