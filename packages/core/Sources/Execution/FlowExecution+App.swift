import CrampetDevice
import CrampetFlows
import CrampetPrimitives

extension FlowExecution {
  /// Sets up the device as a flow needs: system prompts prevented or shown (D28), a fresh install
  /// with `clearState`, permissions, then the launch (D25 for called flows). A flow that doesn't say
  /// prevents the prompts at the top level and keeps its caller's choice when called.
  func prepare(
    _ preconditions: Flow.Preconditions, variables: Variables, isTopLevel: Bool
  ) async throws {
    if let prompts = preconditions.systemPrompts ?? (isTopLevel ? .prevent : nil) {
      try await runner.lifecycle.prepare(
        runner.device, settings: DeviceSettings(preventsSystemPrompts: prompts == .prevent))
    }
    if preconditions.launchApp?.clearState == true { try await reinstall() }
    for (permission, state) in preconditions.permissions.sorted(by: {
      $0.key.rawValue < $1.key.rawValue
    }) {
      try await runner.lifecycle.setPermission(
        permission, state, appID: appID, on: runner.device)
    }
    if let launch = preconditions.launchApp { try await self.launch(launch, variables: variables) }
  }

  /// Launches the app (relaunching it if it's running) and waits for it to be in the foreground.
  func launch(_ launch: AppLaunch, variables: Variables) async throws {
    var arguments: [String] = []
    for argument in launch.arguments { arguments.append(try await resolve(argument, variables)) }
    var environment: [String: String] = [:]
    for (name, value) in launch.environment {
      environment[name] = try await resolve(value, variables)
    }
    try await runner.lifecycle.launch(
      appID, on: runner.device, arguments: arguments, environment: environment)
    try await session.waitUntilForeground(timeout: configuration.defaultTimeout)
  }

  func reinstall() async throws {
    try await runner.lifecycle.reinstall(appID, build: runner.app.build, on: runner.device)
  }

  func screen() async throws -> Size {
    if let latest = await session.latest {
      latest.screen
    } else {
      try await session.observe().screen
    }
  }

  /// The field that has keyboard focus, for `inputText` without a selector.
  func focusedField() async throws -> ElementRef {
    let snapshot = try await session.observe()
    guard let field = snapshot.root.preOrder.first(where: { $0.traits.contains(.focused) }) else {
      throw CrampetError(
        code: .notFocused, message: "No field has keyboard focus",
        hint: "Give inputText a selector, or tap the field in an earlier step")
    }
    return field.ref
  }
}
