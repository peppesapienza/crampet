import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import GRDB

/// Run history in the index (`crampet.sqlite`). Each result is written in one transaction with
/// its steps and the versions of every flow that ran; each distinct flow text is stored once
/// (D23).
public struct SQLiteRunRepository: RunRepository {
  let store: IndexStore

  public init(store: IndexStore) {
    self.store = store
  }

  public func insert(_ run: Run) async throws {
    guard (run.status == .running) == (run.finishedAt == nil) else {
      throw CrampetError(
        code: .invalidArguments,
        message:
          "Run \(run.id) is \(run.status.rawValue) but \(run.finishedAt == nil ? "has no" : "has a") finish time.",
        hint: "A running run has no finish time; a finished one has one.")
    }
    try await store.write("record run \(run.id)") { db in
      let setup = run.setup
      try db.execute(
        sql: """
          INSERT INTO run (
            id, project_id, session_id, status, started_at, finished_at, platform, device_name,
            os_name, os_version, locale, build, git_commit, git_dirty, started_by, environment,
            heal_mode)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          """,
        arguments: [
          run.id.description, run.projectID.rawValue, run.sessionID.description,
          run.status.rawValue, run.startedAt.indexColumn, run.finishedAt?.indexColumn,
          setup.platform.rawValue,
          setup.deviceName, setup.osName, setup.osVersion.description, setup.locale.rawValue,
          setup.build, setup.revision?.commit, setup.revision?.isDirty, setup.trigger.rawValue,
          setup.environment, setup.healMode.rawValue,
        ])
    }
  }

  @discardableResult
  public func append(
    _ result: RunResult, flows: [FlowID: String], finishedAt: Date, to run: RunID
  ) async throws -> RecordedResult {
    func text(of flow: FlowID) throws -> String {
      guard let text = flows[flow] else {
        throw CrampetError(
          code: .invalidArguments,
          message: "No canonical text for flow \(flow), which ran in \(result.flowID)'s result.")
      }
      return text
    }
    let ownText = try text(of: result.flowID)
    let calledTexts = try result.flowsThatRan.dropFirst().map { ($0, try text(of: $0)) }
    return try await store.write("record \(result.flowID)'s result in run \(run)") { db in
      try db.requireRunning(run)
      let recorded = RecordedResult(
        runID: run, flowID: result.flowID, version: try db.snapshot(of: ownText),
        calledVersions: try Dictionary(
          uniqueKeysWithValues: calledTexts.map { ($0, try db.snapshot(of: $1)) }),
        status: result.status, duration: result.duration.indexPrecision, finishedAt: finishedAt,
        stoppedAt: result.divergence?.path, error: result.divergence?.error,
        steps: result.steps.map { step in
          RecordedStep(
            path: step.path, flowID: step.flowID, status: step.status,
            duration: step.duration.indexPrecision, warnings: step.warnings, error: step.error)
        })
      try db.insert(recorded)
      return recorded
    }
  }

  public func finish(_ run: RunID, status: Run.Status, at date: Date) async throws {
    guard status != .running else {
      throw CrampetError(code: .invalidArguments, message: "Run \(run) can't finish as running.")
    }
    try await store.write("finish run \(run)") { db in
      try db.execute(
        sql: "UPDATE run SET status = ?, finished_at = ? WHERE id = ? AND status = 'running'",
        arguments: [status.rawValue, date.indexColumn, run.description])
      if db.changesCount == 0 {
        // Nothing changed: say whether the run is missing or already finished.
        try db.requireRunning(run)
      }
    }
  }

  public func run(_ id: RunID) async throws -> Run? {
    try await store.read("read run \(id)") { db in
      try Row.fetchOne(db, sql: "SELECT * FROM run WHERE id = ?", arguments: [id.description])
        .map(Run.init(row:))
    }
  }

  public func results(in run: RunID) async throws -> [RecordedResult] {
    try await store.read("read run \(run)'s results") { db in
      try db.results(
        sql: "SELECT * FROM run_result WHERE run_id = ? ORDER BY position",
        arguments: [run.description])
    }
  }

  public func runs(in project: ProjectID, limit: Int) async throws -> [Run] {
    try await store.read("read \(project)'s runs") { db in
      try Row.fetchAll(
        db, sql: "SELECT * FROM run WHERE project_id = ? ORDER BY started_at DESC LIMIT ?",
        arguments: [project.rawValue, limit]
      ).map(Run.init(row:))
    }
  }

  public func history(
    of flow: FlowID, in project: ProjectID, status: RunResult.Status?, limit: Int
  ) async throws -> [RecordedResult] {
    try await store.read("read \(flow)'s history") { db in
      try db.results(
        sql: """
          SELECT run_result.* FROM run_result JOIN run ON run.id = run_result.run_id
          WHERE run.project_id = :project AND run_result.flow_id = :flow
            AND (:status IS NULL OR run_result.status = :status)
          ORDER BY run_result.finished_at DESC, run_result.id DESC
          LIMIT :limit
          """,
        arguments: [
          "project": project.rawValue, "flow": flow.rawValue, "status": status?.rawValue,
          "limit": limit,
        ])
    }
  }

  public func flowText(_ snapshot: FlowSnapshotID) async throws -> String? {
    try await store.read("read flow snapshot \(snapshot)") { db in
      try String.fetchOne(
        db, sql: "SELECT text FROM flow_snapshot WHERE id = ?", arguments: [snapshot.rawValue])
    }
  }
}

extension Database {
  /// Throws `INVALID_ARGS` unless `run` exists and is still running: a finished run is immutable.
  fileprivate func requireRunning(_ run: RunID) throws {
    let status = try String.fetchOne(
      self, sql: "SELECT status FROM run WHERE id = ?", arguments: [run.description])
    guard let status else {
      throw CrampetError(code: .invalidArguments, message: "No run \(run) in the index.")
    }
    guard status == Run.Status.running.rawValue else {
      throw CrampetError(
        code: .invalidArguments, message: "Run \(run) has finished (\(status)); it can't change.")
    }
  }

  /// The version of a canonical flow text: its snapshot, stored the first time it's seen (D23).
  /// The write transaction is `IMMEDIATE`, so no other writer can store the text in between.
  fileprivate func snapshot(of text: String) throws -> FlowSnapshotID {
    let key = text.lookupKey
    if let id = try Int64.fetchOne(
      self, sql: "SELECT id FROM flow_snapshot WHERE text_key = ? AND text = ?",
      arguments: [key, text])
    {
      return FlowSnapshotID(rawValue: id)
    }
    try execute(
      sql: "INSERT INTO flow_snapshot (text_key, text) VALUES (?, ?)", arguments: [key, text])
    return FlowSnapshotID(rawValue: lastInsertedRowID)
  }

  fileprivate func insert(_ result: RecordedResult) throws {
    let run = result.runID.description
    let position =
      try Int.fetchOne(
        self, sql: "SELECT COALESCE(MAX(position) + 1, 0) FROM run_result WHERE run_id = ?",
        arguments: [run]) ?? 0
    try execute(
      sql: """
        INSERT INTO run_result (
          run_id, position, flow_id, flow_snapshot_id, status, duration_ms, finished_at,
          stopped_at, error_code, error_message, error_hint)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
      arguments: [
        run, position, result.flowID.rawValue, result.version.rawValue, result.status.rawValue,
        result.duration.milliseconds, result.finishedAt.indexColumn, result.stoppedAt?.column,
        result.error?.code.rawValue, result.error?.message, result.error?.hint,
      ])
    let id = lastInsertedRowID
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    for (flow, version) in result.calledVersions {
      try execute(
        sql: """
          INSERT INTO run_result_called_flow (result_id, flow_id, flow_snapshot_id)
          VALUES (?, ?, ?)
          """,
        arguments: [id, flow.rawValue, version.rawValue])
    }
    for (position, step) in result.steps.enumerated() {
      try execute(
        sql: """
          INSERT INTO step_result (
            result_id, position, path, flow_id, status, duration_ms, warnings, error_code,
            error_message, error_hint)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          """,
        arguments: [
          id, position, step.path.column, step.flowID.rawValue, step.status.rawValue,
          step.duration.milliseconds,
          String(decoding: try encoder.encode(step.warnings), as: UTF8.self),
          step.error?.code.rawValue,
          step.error?.message, step.error?.hint,
        ])
    }
  }

  /// The results `sql` selects (`run_result` rows), each with its called flows and steps, which
  /// are read in one query each for all of them.
  fileprivate func results(sql: String, arguments: StatementArguments) throws -> [RecordedResult] {
    let rows = try Row.fetchAll(self, sql: sql, arguments: arguments)
    let ids: [Int64] = try rows.map { try $0.decode(forColumn: "id") }
    guard !ids.isEmpty else { return [] }
    let selected = "result_id IN (\(databaseQuestionMarks(count: ids.count)))"

    var called: [Int64: [FlowID: FlowSnapshotID]] = [:]
    for row in try Row.fetchAll(
      self, sql: "SELECT * FROM run_result_called_flow WHERE \(selected)",
      arguments: StatementArguments(ids))
    {
      let flow = FlowID(rawValue: try row.decode(forColumn: "flow_id"))
      called[try row.decode(forColumn: "result_id"), default: [:]][flow] = FlowSnapshotID(
        rawValue: try row.decode(forColumn: "flow_snapshot_id"))
    }

    let decoder = JSONDecoder()
    var steps: [Int64: [RecordedStep]] = [:]
    for row in try Row.fetchAll(
      self, sql: "SELECT * FROM step_result WHERE \(selected) ORDER BY result_id, position",
      arguments: StatementArguments(ids))
    {
      steps[try row.decode(forColumn: "result_id"), default: []].append(
        try RecordedStep(row: row, decoder: decoder))
    }

    return try zip(rows, ids).map { row, id in
      try RecordedResult(row: row, calledVersions: called[id] ?? [:], steps: steps[id] ?? [])
    }
  }
}

extension Run {
  fileprivate init(row: Row) throws {
    let commit: String? = try row.decode(forColumn: "git_commit")
    let isDirty: Bool? = try row.decode(forColumn: "git_dirty")
    let revision: Revision? =
      if let commit { Revision(commit: commit, isDirty: isDirty ?? false) } else { nil }
    let setup = Setup(
      platform: try row.enumValue("platform"), deviceName: try row.decode(forColumn: "device_name"),
      osName: try row.decode(forColumn: "os_name"), osVersion: try row.parsed("os_version"),
      locale: try row.parsed("locale"), build: try row.decode(forColumn: "build"),
      revision: revision, trigger: try row.enumValue("started_by"),
      environment: try row.decode(forColumn: "environment"),
      healMode: try row.enumValue("heal_mode"))
    self.init(
      id: RunID(rawValue: try row.parsed("id")),
      projectID: ProjectID(rawValue: try row.decode(forColumn: "project_id")),
      sessionID: SessionID(rawValue: try row.parsed("session_id")), setup: setup,
      startedAt: try row.date("started_at"), status: try row.enumValue("status"),
      finishedAt: try row.dateIfPresent("finished_at"))
  }
}

extension RecordedResult {
  fileprivate init(
    row: Row, calledVersions: [FlowID: FlowSnapshotID], steps: [RecordedStep]
  ) throws {
    self.init(
      runID: RunID(rawValue: try row.parsed("run_id")),
      flowID: FlowID(rawValue: try row.decode(forColumn: "flow_id")),
      version: FlowSnapshotID(rawValue: try row.decode(forColumn: "flow_snapshot_id")),
      calledVersions: calledVersions, status: try row.enumValue("status"),
      duration: .milliseconds(try row.decode(Int64.self, forColumn: "duration_ms")),
      finishedAt: try row.date("finished_at"),
      stoppedAt: try row.decode(String?.self, forColumn: "stopped_at").map(StepPath.init(column:)),
      error: try row.error(), steps: steps)
  }
}

extension RecordedStep {
  fileprivate init(row: Row, decoder: JSONDecoder) throws {
    let warnings: String = try row.decode(forColumn: "warnings")
    self.init(
      path: StepPath(column: try row.decode(forColumn: "path")),
      flowID: FlowID(rawValue: try row.decode(forColumn: "flow_id")),
      status: try row.enumValue("status"),
      duration: .milliseconds(try row.decode(Int64.self, forColumn: "duration_ms")),
      warnings: try decoder.decode([StepResult.Warning].self, from: Data(warnings.utf8)),
      error: try row.error())
  }
}

extension StepPath {
  /// Step ids joined by `/`; empty for preconditions (a step may be called `preconditions`).
  fileprivate var column: String { ids.map(\.rawValue).joined(separator: "/") }

  fileprivate init(column: String) {
    self.init(column.split(separator: "/").map { Step.ID(rawValue: String($0)) })
  }
}

extension String {
  /// FNV-1a (64-bit) of the UTF-8 bytes: the same in every process and on every machine, unlike
  /// `Hasher`, so it can be stored. It only narrows the lookup of a flow snapshot; texts are still
  /// compared whole, so a collision costs nothing (D23).
  fileprivate var lookupKey: Int64 {
    var hash: UInt64 = 0xcbf2_9ce4_8422_2325
    for byte in utf8 {
      hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01b3
    }
    return Int64(bitPattern: hash)
  }
}

extension Row {
  /// A closed enum column; an unknown value means the index is from a newer Crampet.
  fileprivate func enumValue<T: RawRepresentable>(_ column: String) throws -> T
  where T.RawValue == String {
    try parsed(column, T.init(rawValue:))
  }

  fileprivate func parsed(_ column: String) throws -> UUID {
    try parsed(column, UUID.init(uuidString:))
  }

  fileprivate func parsed(_ column: String) throws -> OSVersion {
    try parsed(column, OSVersion.init(_:))
  }

  fileprivate func parsed(_ column: String) throws -> DeviceLocale {
    try parsed(column, DeviceLocale.init(rawValue:))
  }

  private func parsed<T>(_ column: String, _ parse: (String) -> T?) throws -> T {
    let text: String = try decode(forColumn: column)
    guard let value = parse(text) else {
      throw CrampetError(
        code: .storageFailed, message: "Unexpected \(column) in the index: \(text)",
        hint: "The index may be from a newer Crampet; it can be rebuilt from the event logs.")
    }
    return value
  }

  /// The `error_code`, `error_message` and `error_hint` columns; `nil` without a code.
  fileprivate func error() throws -> CrampetError? {
    guard try decode(String?.self, forColumn: "error_code") != nil else { return nil }
    return CrampetError(
      code: try enumValue("error_code"), message: try decode(forColumn: "error_message"),
      hint: try decode(forColumn: "error_hint"))
  }
}
