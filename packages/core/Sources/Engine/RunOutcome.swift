import CrampetPrimitives

/// How a run session ended, from its events: the verdict `crampet run`'s exit code and the app
/// show.
public enum RunOutcome: Sendable, Hashable {
  /// Every flow it ran passed; skipped flows don't count (D41).
  case passed
  /// A flow found the app not as it expects.
  case failed
  /// The run or a flow couldn't go on (a build, the device, the driver), or the session didn't end
  /// (its process died: `abandoned`).
  case error
  case cancelled

  /// `cancelled` wins, as someone stopped it; then `failed`, which an error in a later flow
  /// mustn't hide; then `error`.
  public init(state: SessionState?, results: [SessionEvent.FlowRecord]) {
    self =
      if state == .cancelled {
        .cancelled
      } else if results.contains(where: { $0.status == .failed }) {
        .failed
      } else if state != .completed || results.contains(where: { $0.status == .error }) {
        .error
      } else {
        .passed
      }
  }
}
