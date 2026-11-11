import CrampetDevice
import CrampetPrimitives
import Foundation

/// What a device call reports that the trace needs: the screen it started from and how it ended.
protocol TracedReport: Sendable {
  var screenBefore: Snapshot? { get }
  var traceOutcome: InteractionTrace.Action.Outcome { get }
}

extension DeviceSession.ActionReport: TracedReport {
  var screenBefore: Snapshot? { before }
  var traceOutcome: InteractionTrace.Action.Outcome { changed ? .changed : .unchanged }
}

extension DeviceSession.WaitReport: TracedReport {
  var screenBefore: Snapshot? { before }
  var traceOutcome: InteractionTrace.Action.Outcome {
    guard held else { return .timedOut }
    return before.map { snapshot.sameContent(as: $0) } == true ? .unchanged : .changed
  }
}

/// A relaunch: the app started over, so the screen changed whatever it shows.
struct Relaunched: TracedReport {
  var screenBefore: Snapshot? { nil }
  var traceOutcome: InteractionTrace.Action.Outcome { .changed }
}

extension DeviceTools {
  /// Runs `call` and records it in the trace, with `target` resolved on the screen it started
  /// from. A call that throws is recorded as `failed`, its element resolved on the latest screen
  /// before it, so a refusal (a dangerous label, `TARGET_NOT_FOUND`) shows; a stale ref names no
  /// element and isn't. Invalid arguments throw before this and a spent budget before the tool
  /// runs, so neither is: nothing was tried on the device.
  ///
  /// - Parameter kind: Given how long the call took, for `wait_for`.
  @discardableResult
  func traced<Report: TracedReport>(
    _ kind: (_ took: Duration) -> InteractionTrace.Action.Kind,
    on target: (Snapshot) -> ElementRef?,
    _ call: () async throws -> Report
  ) async throws -> Report {
    guard let recorder else { return try await call() }
    let (at, start) = (Date(), ContinuousClock.now)
    let earlier = await session.latest
    func resolved(on screen: Snapshot?) -> (ref: ElementRef, screen: Snapshot)? {
      screen.flatMap { screen in target(screen).map { ($0, screen) } }
    }
    let report: Report
    do {
      report = try await call()
    } catch let error as CancellationError {
      throw error
    } catch {
      recorder.record(
        at: at, kind(ContinuousClock.now - start), on: resolved(on: earlier),
        outcome: .failed(message: "\(error)"))
      throw error
    }
    recorder.record(
      at: at, kind(ContinuousClock.now - start), on: resolved(on: report.screenBefore),
      outcome: report.traceOutcome)
    return report
  }

  @discardableResult
  func traced<Report: TracedReport>(
    _ kind: InteractionTrace.Action.Kind, on ref: ElementRef? = nil,
    _ call: () async throws -> Report
  ) async throws -> Report {
    try await traced({ _ in kind }, on: { _ in ref }, call)
  }
}
