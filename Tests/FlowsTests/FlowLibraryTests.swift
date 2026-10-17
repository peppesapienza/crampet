import CrampetPrimitives
import Testing

@testable import CrampetFlows

struct FlowLibraryTests {
  @Test func indexesFlowsByTheirIDsWhereverTheirFilesAre() throws {
    let library = try FlowLibrary(files: [
      "pay/card.flow.yaml": flowFile("pay.single-use-card", calls: ["auth.login"]),
      "login.flow.yaml": flowFile("auth.login"),
    ])

    #expect(library.flows.map(\.id) == ["auth.login", "pay.single-use-card"])
    #expect(library.path(of: "auth.login") == "login.flow.yaml")
    #expect(try library.flow("pay.single-use-card").steps.count == 2)
    #expect(throws: CrampetError.self) { try library.flow("auth.logout") }
  }

  @Test func refusesTwoFlowsWithOneID() {
    #expect {
      try FlowLibrary(files: [
        "auth/login.flow.yaml": flowFile("auth.login"),
        "old/login.flow.yaml": flowFile("auth.login"),
      ])
    } throws: { error in
      let error = error as? CrampetError
      return error?.code == .flowInvalid
        && error?.message
          == "auth/login.flow.yaml, old/login.flow.yaml all have the id `auth.login`"
    }
  }

  @Test func refusesARunFlowToAMissingFlowWithItsLineAndStep() {
    #expect {
      try FlowLibrary(files: ["pay/card.flow.yaml": flowFile("pay.card", calls: ["auth.login"])])
    } throws: { error in
      let error = error as? CrampetError
      return error?.code == .flowInvalid
        && error?.message
          == "pay/card.flow.yaml:11:21: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    }
  }

  @Test func reportsEveryProblemAtOnce() {
    #expect {
      try FlowLibrary(files: [
        "a.flow.yaml": flowFile("a"),
        "b.flow.yaml": flowFile("a"),
        "c.flow.yaml": "crampet: 0\nid: c\n",
        // Calls the flow that doesn't read: reported once, by c.flow.yaml.
        "d.flow.yaml": flowFile("d", calls: ["c"]),
      ])
    } throws: { error in
      let message = (error as? CrampetError)?.message ?? ""
      return message.hasPrefix("2 problems with the flows:\n- a.flow.yaml, b.flow.yaml all have")
        && message.contains("\n- c.flow.yaml")
    }
  }

  @Test func readsAnEmptyProject() throws {
    #expect(try FlowLibrary(files: [:]).flows.isEmpty)
  }

  @Test func selectsByIDOrTag() throws {
    let library = try FlowLibrary(files: [
      "a.flow.yaml": flowFile("auth.login", tags: ["smoke", "auth"]),
      "b.flow.yaml": flowFile("pay.card", tags: ["pay"]),
      "c.flow.yaml": flowFile("settings.open"),
    ])

    #expect(try library.selected() == ["auth.login", "pay.card", "settings.open"])
    #expect(try library.selected(ids: ["settings.open"]) == ["settings.open"])
    #expect(try library.selected(tags: ["smoke"]) == ["auth.login"])
    #expect(
      try library.selected(ids: ["settings.open"], tags: ["pay", "auth"])
        == ["auth.login", "pay.card", "settings.open"])
  }

  @Test func refusesASelectionOfNothing() throws {
    let library = try FlowLibrary(files: ["a.flow.yaml": flowFile("auth.login", tags: ["smoke"])])

    #expect {
      try library.selecting(ids: ["auth.logn"], environment: nil)
    } throws: { error in
      (error as? CrampetError)?.message == "No flow has the id `auth.logn`"
    }
    #expect {
      try library.selecting(ids: ["auth.login"], tags: ["smoek"], environment: nil)
    } throws: { error in
      (error as? CrampetError)?.code == .invalidArguments
    }
  }

  @Test func selectsTheFlowsThatRunInTheEnvironment() throws {
    // `pay.card` names no environment, but calls `auth.login`, which runs only in staging.
    let library = try FlowLibrary(files: [
      "a.flow.yaml": flowFile("auth.login", env: ["staging"]),
      "b.flow.yaml": flowFile("pay.card", calls: ["auth.login"]),
      "c.flow.yaml": flowFile("settings.open"),
      "d.flow.yaml": flowFile("admin.reset", env: ["local", "staging"]),
    ])

    #expect(
      try library.selected(environment: "staging")
        == ["admin.reset", "auth.login", "pay.card", "settings.open"])

    let local = try library.selecting(environment: "local")
    #expect(local.flows.map(\.id) == ["admin.reset", "settings.open"])
    #expect(local.skipped.map(\.flow) == ["auth.login", "pay.card"])
    #expect(
      local.skipped.map(\.description) == [
        "it runs only in `staging`", "it calls `auth.login`, which runs only in `staging`",
      ])

    // Without an environment, only the flows that name none run.
    let none = try library.selecting(environment: nil)
    #expect(none.flows.map(\.id) == ["settings.open"])
    #expect(none.skipped.first?.description == "it runs only in `local` and `staging`")
  }

  @Test func refusesAFlowNamedByIDThatCantRunInTheEnvironment() throws {
    let library = try FlowLibrary(files: [
      "a.flow.yaml": flowFile("auth.login", tags: ["pay"], env: ["staging"]),
      "b.flow.yaml": flowFile("pay.card", tags: ["pay"], calls: ["auth.login"]),
    ])

    #expect {
      try library.selecting(ids: ["pay.card"], environment: "prod")
    } throws: { error in
      let error = error as? CrampetError
      return error?.code == .invalidArguments
        && error?.message
          == "`pay.card` can't run in `prod`: it calls `auth.login`, which runs only in `staging`"
    }
    #expect {
      try library.selecting(ids: ["auth.login"], environment: nil)
    } throws: { error in
      (error as? CrampetError)?.message
        == "`auth.login` can't run without an environment: it runs only in `staging`"
    }
    // Picked by tag, they're skipped instead.
    #expect(try library.selecting(tags: ["pay"], environment: "prod").skipped.count == 2)
  }

  @Test func followsCallsOnlyOnceEach() throws {
    // `a` and `b` call each other: the runner refuses the loop when it gets there.
    let library = try FlowLibrary(files: [
      "a.flow.yaml": flowFile("a", calls: ["b"]),
      "b.flow.yaml": flowFile("b", calls: ["a", "c"]),
      "c.flow.yaml": flowFile("c", env: ["staging"]),
    ])

    #expect(try library.restriction(of: library.flow("a"), in: "staging") == nil)
    #expect(try library.restriction(of: library.flow("a"), in: "prod")?.restrictedBy == "c")
    #expect(try library.reachable(from: [library.flow("b")]).map(\.id) == ["a", "b", "c"])
    #expect(try library.reachable(from: [library.flow("c")]).map(\.id) == ["c"])
  }

  @Test func savesANewFlowAtThePathItsIDImplies() throws {
    let library = try FlowLibrary(files: ["login.flow.yaml": flowFile("auth.login")])
    let card = try Flow(yaml: flowFile("pay.card", calls: ["auth.login"]))

    let (saved, path) = try library.saving(card)

    #expect(path == "pay/card.flow.yaml")
    #expect(saved.flows.map(\.id) == ["auth.login", "pay.card"])
    #expect(saved.path(of: "pay.card") == "pay/card.flow.yaml")
  }

  @Test func savesAFlowOverItsOwnFile() throws {
    let library = try FlowLibrary(files: ["login.flow.yaml": flowFile("auth.login")])
    let login = try Flow(yaml: flowFile("auth.login", tags: ["smoke"]))

    let (saved, path) = try library.saving(login)

    #expect(path == "login.flow.yaml")
    #expect(try saved.flow("auth.login").tags == ["smoke"])
  }

  @Test func refusesASaveThatBreaksTheSet() throws {
    let library = try FlowLibrary(files: ["auth/login.flow.yaml": flowFile("auth.other")])

    #expect {
      try library.saving(try Flow(yaml: flowFile("auth.login")))
    } throws: { error in
      (error as? CrampetError)?.message
        == "Can't save `auth.login` at auth/login.flow.yaml: the flow `auth.other` is there"
    }
    #expect {
      try library.saving(try Flow(yaml: flowFile("pay.card", calls: ["auth.login"])))
    } throws: { error in
      (error as? CrampetError)?.message
        == "pay/card.flow.yaml:12:12: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    }
  }

  @Test func impliesAPathFromAnID() {
    #expect(FlowID("auth.login").filePath == "auth/login.flow.yaml")
    #expect(FlowID("smoke").filePath == "smoke.flow.yaml")
  }
}

/// A valid flow file: a `hideKeyboard` step, then a `runFlow` step (`c1`, `c2`, …) per call. With
/// no tags, the first call's `ref` is on line 11, column 21.
private func flowFile(
  _ id: String, tags: [String] = [], env: [String] = [], calls: [String] = []
) -> String {
  var lines = ["crampet: 0", "id: \(id)", "name: Name", "intent: Intent"]
  if !tags.isEmpty { lines.append("tags: [\(tags.joined(separator: ", "))]") }
  if !env.isEmpty { lines.append("env: [\(env.joined(separator: ", "))]") }
  lines += ["steps:", "  - id: s1", "    intent: Hide it", "    hideKeyboard: {}"]
  for (index, call) in calls.enumerated() {
    lines += ["  - id: c\(index + 1)", "    intent: Call it", "    runFlow: { ref: \(call) }"]
  }
  return lines.joined(separator: "\n") + "\n"
}

extension FlowLibrary {
  /// The ids of the flows `selecting` runs.
  fileprivate func selected(
    ids: [FlowID] = [], tags: [String] = [], environment: String? = nil
  ) throws -> [FlowID] {
    try selecting(ids: ids, tags: tags, environment: environment).flows.map(\.id)
  }
}
