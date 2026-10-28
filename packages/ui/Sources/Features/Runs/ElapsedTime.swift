import CrampetDesignSystem
import SwiftUI

/// How long a session has run so far, counting while it does.
struct ElapsedTime: View {
  let since: Date

  var body: some View {
    TimelineView(.periodic(from: .now, by: 1)) { timeline in
      Text(
        Duration.seconds(max(0, timeline.date.timeIntervalSince(since)).rounded()).formatted(
          // Whole seconds, since it ticks by the second, and two units so a run that was left
          // behind reads `1d 1h` rather than `1,461m`.
          .units(allowed: [.days, .hours, .minutes, .seconds], width: .narrow, maximumUnitCount: 2)
        ))
    }
  }
}
