import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// Runs flows deterministically: no LLM, ever (boundary 4). It drives one app on one device
/// through a `DeviceSession`, finds elements with `SelectorMatcher`, and stops at the first step
/// that fails, keeping the evidence triage and healing start from.
///
/// - Every selector step waits for its element (D14); while it waits, the runner answers known OS
///   interruptions and fails on any other prompt (D15).
/// - "Visible" means on screen (D27); acting only needs the element in the tree, since the driver
///   scrolls it in.
/// - A called flow's preconditions run before its steps (D25).
/// - Every step keeps its snapshot; screenshots as configured (D26).
/// - Typed text is never in results or events, so secrets don't leak through them.
public struct Runner: Sendable {
  /// A finished run, and the session it used: healing picks the device up where the run left it.
  public struct Outcome: Sendable {
    public let result: RunResult
    public let session: DeviceSession
  }

  public let app: AppUnderTest
  public let device: DeviceID
  public let configuration: Configuration
  let lifecycle: any DeviceLifecycle
  let driver: any UIDriver
  let flows: any FlowSource

  /// - Parameter driver: connected to `device`.
  public init(
    app: AppUnderTest, device: DeviceID, lifecycle: some DeviceLifecycle, driver: some UIDriver,
    flows: some FlowSource, configuration: Configuration = Configuration()
  ) {
    self.app = app
    self.device = device
    self.lifecycle = lifecycle
    self.driver = driver
    self.flows = flows
    self.configuration = configuration
  }

  /// Runs `flow`'s preconditions, then its steps in order, until one fails. `events` hears about
  /// each step as it starts and finishes.
  ///
  /// The runner launches the app only where the flow says so (`launchApp` in preconditions or a
  /// step), as Maestro does.
  ///
  /// - Throws: only `CancellationError`. Everything else ends the run with a divergence.
  public func run(
    _ flow: Flow, variables: Variables,
    events: @escaping @Sendable (RunEvent) -> Void = { _ in }
  ) async throws -> Outcome {
    let session = DeviceSession(
      appID: app.appID, driver: driver, settleTimeout: configuration.settleTimeout,
      pollInterval: configuration.pollInterval)
    let execution = FlowExecution(runner: self, session: session, events: events)
    let clock = ContinuousClock()
    let start = clock.now
    let stop = try await execution.run(flow, at: .preconditions, variables: variables)
    let divergence: Divergence? =
      if let stop { await execution.divergence(at: stop) } else { nil }
    let result = RunResult(
      flowID: flow.id, status: stop?.status ?? .passed, duration: clock.now - start,
      steps: execution.steps, divergence: divergence)
    return Outcome(result: result, session: session)
  }
}
