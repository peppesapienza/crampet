import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// One `Runner.run`: works through the steps, records their results and gathers the evidence of
/// where it stopped. Used by one task at a time. Its steps are in `FlowExecution+Steps.swift`,
/// finding their elements in `+Finding` and setting up the app in `+App`.
final class FlowExecution {
  struct Stop {
    let path: StepPath
    let flowID: FlowID
    let intent: String
    let error: CrampetError

    /// `failed` when the app wasn't as the flow expects; `error` when the run couldn't go on.
    var status: RunResult.Status {
      path == .preconditions || !error.code.isAboutTheApp ? .error : .failed
    }
  }

  let runner: Runner
  let session: DeviceSession
  private let events: @Sendable (RunEvent) -> Void
  let clock = ContinuousClock()
  /// For crash reports: only those written during this run count.
  private let startedAt = Date.now
  private(set) var steps: [StepResult] = []
  /// The secrets typed or passed to the app so far, by name, so evidence can be redacted
  /// (boundary 7).
  private var secrets: [String: String] = [:]

  init(runner: Runner, session: DeviceSession, events: @escaping @Sendable (RunEvent) -> Void) {
    self.runner = runner
    self.session = session
    self.events = events
  }

  var appID: String { runner.app.appID }
  var configuration: Runner.Configuration { runner.configuration }

  /// Runs `flow`, called from the step at `caller` (`.preconditions` for the top-level flow).
  /// Returns where it stopped, or `nil` when every step passed.
  func run(
    _ flow: Flow, at caller: StepPath, variables: Variables, callers: [FlowID] = []
  ) async throws -> Stop? {
    do {
      try await prepare(
        flow.preconditions, variables: variables, isTopLevel: caller == .preconditions)
    } catch {
      return Stop(path: caller, flowID: flow.id, intent: flow.intent, error: try wrapped(error))
    }
    let matcher = SelectorMatcher { try variables.value($0) }
    let callers = callers + [flow.id]
    for step in flow.steps {
      try Task.checkCancellation()
      let path = caller.appending(step.id)
      events(.stepStarted(path, flowID: flow.id, intent: step.intent))
      let start = clock.now
      var warnings: [StepResult.Warning] = []
      do {
        let context = StepContext(
          path: path, variables: variables, matcher: matcher, callers: callers,
          timeout: step.timeout ?? configuration.defaultTimeout)
        if let stop = try await perform(step.action, context, warnings: &warnings) {
          await record(path, of: flow, .failed, since: start, error: stop.error, evidence: false)
          return stop
        }
        // A called flow's steps have their own evidence.
        let calls = if case .runFlow = step.action { true } else { false }
        await record(path, of: flow, .passed, since: start, warnings: warnings, evidence: !calls)
      } catch {
        let error = try wrapped(error)
        if step.isOptional, error.code == .targetNotFound {
          await record(path, of: flow, .skipped, since: start, warnings: warnings, error: error)
          continue
        }
        await record(path, of: flow, .failed, since: start, warnings: warnings, error: error)
        return Stop(path: path, flowID: flow.id, intent: step.intent, error: error)
      }
    }
    return nil
  }

  /// The evidence of where the run stopped. Best effort: whatever can't be had is `nil`.
  func divergence(at stop: Stop) async -> Divergence {
    // A separate process from the driver's: it needn't wait for the snapshot.
    let (lifecycle, device) = (runner.lifecycle, runner.device)
    async let screenshot = try? lifecycle.screenshot(on: device)
    let latest = await session.latest
    let snapshot = (try? await session.observe()) ?? latest
    let appState = try? await session.appState()
    let crash =
      appState == .notRunning
      ? try? await lifecycle.crashReport(appID: appID, on: device, since: startedAt) : nil
    return await Divergence(
      path: stop.path, flowID: stop.flowID, intent: stop.intent, error: stop.error,
      snapshot: snapshot?.redactingSecrets(secrets), screenshot: screenshot, appState: appState,
      crash: crash)
  }

  /// `template` with its variables replaced, remembering the secrets it used.
  func resolve(_ template: Template, _ variables: Variables) async throws -> String {
    let secrets = try await variables.secrets(in: template)
    self.secrets.merge(secrets) { $1 }
    return try variables.resolve(template, secrets: secrets)
  }

  private func record(
    _ path: StepPath, of flow: Flow, _ status: StepResult.Status,
    since start: ContinuousClock.Instant,
    warnings: [StepResult.Warning] = [], error: CrampetError? = nil, evidence: Bool = true
  ) async {
    let snapshot = evidence ? await session.latest?.redactingSecrets(secrets) : nil
    let screenshot =
      evidence && status != .failed && configuration.screenshots == .everyStep
      ? try? await runner.lifecycle.screenshot(on: runner.device) : nil
    let result = StepResult(
      path: path, flowID: flow.id, status: status, duration: clock.now - start,
      warnings: warnings, error: error, snapshot: snapshot, screenshot: screenshot)
    steps.append(result)
    events(.stepFinished(result))
  }

  /// `error` as a `CrampetError`; cancellation passes through.
  private func wrapped(_ error: any Error) throws -> CrampetError {
    if error is CancellationError { throw error }
    try Task.checkCancellation()
    return CrampetError(wrapping: error)
  }
}

extension CrampetError.Code {
  /// The driver refused to act because the screen changed after the element was found
  /// (docs/device-layer/interfaces.md §1.1, step 4): finding it again may succeed.
  var isRefusal: Bool {
    [.targetNotFound, .targetAmbiguous, .targetMoved, .targetNotHittable].contains(self)
  }

  /// Whether it says the app isn't as a step expects, rather than that the run couldn't go on.
  fileprivate var isAboutTheApp: Bool {
    isRefusal
      || [
        .selectorNotFound, .ambiguousSelector, .appNotRunning, .notFocused, .keyboardNotReady,
        .alertNotFound, .timeout, .assertionFailed,
      ].contains(self)
  }
}
