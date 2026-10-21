import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Testing

/// `Variables.check`: a run's `${vars.…}` are checked before it starts, through the flows it
/// calls.
struct VariablesTests {
  /// `pay.card` launches with `${vars.API_HOST}`, then calls `auth.login`, passing it `NAME`;
  /// `auth.login` types `${vars.EMAIL}` and asserts a greeting with `${vars.NAME}`.
  static let library = try! FlowLibrary(files: [
    "auth/login.flow.yaml": """
    crampet: 0
    id: auth.login
    name: Log in
    intent: Log in
    steps:
      - id: s1
        intent: Type the email
        inputText: { selector: { id: signIn.email }, text: "${vars.EMAIL}" }
      - id: s2
        intent: The greeting names the user
        assertVisible: { selector: { label: "Hi ${vars.NAME}" } }
    """,
    "pay/card.flow.yaml": """
    crampet: 0
    id: pay.card
    name: Card
    intent: Log in and see the card
    preconditions:
      launchApp: { arguments: ["-host", "${vars.API_HOST}"] }
    steps:
      - id: s1
        intent: Log in
        runFlow: { ref: auth.login, vars: { NAME: "${vars.USER_NAME}" } }
      - id: s2
        intent: The card is shown
        assertVisible: { selector: { id: "card.${platform}" } }
    """,
  ])

  @Test func passesWhenEveryVariableHasAValue() throws {
    try variables(["API_HOST": "h", "USER_NAME": "Ada", "EMAIL": "e"])
      .check([Self.library.flow("pay.card")], in: Self.library)
    // Run on its own, `auth.login` takes NAME from the environment.
    try variables(["EMAIL": "e", "NAME": "Ada"])
      .check([Self.library.flow("auth.login")], in: Self.library)
  }

  @Test func namesEachMissingVariableAndWhereItsUsed() throws {
    let flows = [try Self.library.flow("pay.card")]

    #expect {
      try variables(["USER_NAME": "Ada"]).check(flows, in: Self.library)
    } throws: { error in
      let error = error as? CrampetError
      return error?.code == .invalidArguments
        && error?.message
          == """
          No values for ${vars.API_HOST} (`pay.card` preconditions), \
          ${vars.EMAIL} (`auth.login` step s1)
          """
        && error?.hint?.contains(".crampet/env/<name>.env") == true
    }
    // `pay.card` passes NAME to `auth.login`, so only a direct run of `auth.login` needs it.
    #expect {
      try variables(["EMAIL": "e"]).check([Self.library.flow("auth.login")], in: Self.library)
    } throws: { error in
      (error as? CrampetError)?.message == "No value for ${vars.NAME} (`auth.login` step s2)"
    }
  }

  private func variables(_ values: [String: String]) -> Variables {
    Variables(values: values, runID: "run-1", timestamp: "20261012T120000", platform: .ios) {
      name in throw CrampetError(code: .secretNotFound, message: "No secret \(name)")
    }
  }
}
