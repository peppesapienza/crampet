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
        message: "Run \(run.id) is \(run.status.rawValue), but its finish time disagrees.",
        hint: "A running run has no finish time; a finished one has one.")
    }
    try await store.write("record run \(run.id)") { db in
      var record = RunRecord(run)
      try record.insert(db)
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
      _ = try db.runningRun(run)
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

      let last = try ResultRecord.filter(ResultRecord.Columns.runID == run.description)
        .select(max(ResultRecord.Columns.position), as: Int.self).fetchOne(db)
      var record = ResultRecord(recorded, position: last.map { $0 + 1 } ?? 0)
      let id = try record.insertReturningID(db)
      for (flow, version) in recorded.calledVersions {
        var called = CalledFlowRecord(runResultID: id, flowID: flow, flowSnapshotID: version)
        try called.insert(db)
      }
      for (position, step) in recorded.steps.enumerated() {
        var stepRecord = StepRecord(step, result: id, position: position)
        try stepRecord.insert(db)
      }
      return recorded
    }
  }

  public func finish(_ run: RunID, status: Run.Status, at date: Date) async throws {
    guard status != .running else {
      throw CrampetError(code: .invalidArguments, message: "Run \(run) can't finish as running.")
    }
    try await store.write("finish run \(run)") { db in
      var record = try db.runningRun(run)
      record.status = status
      record.finishedAt = date
      try record.update(db)
    }
  }

  public func run(_ id: RunID) async throws -> Run? {
    try await store.read("read run \(id)") { db in
      try RunRecord.fetchOne(db, key: id.description)?.run
    }
  }

  public func run(inSession session: SessionID) async throws -> Run? {
    try await store.read("read the run of session \(session)") { db in
      try RunRecord.filter(RunRecord.Columns.sessionID == session.description).fetchOne(db)?.run
    }
  }

  public func results(in run: RunID) async throws -> [RecordedResult] {
    try await store.read("read run \(run)'s results") { db in
      try ResultRecord.filter(ResultRecord.Columns.runID == run.description)
        .order(ResultRecord.Columns.position).recorded(db)
    }
  }

  /// Each run's flows that have a result, with their status, in the order they ran: what a list of
  /// runs says of each without reading its steps.
  public func statuses(in runs: [RunID]) async throws
    -> [RunID: [(flow: FlowID, status: RunResult.Status)]]
  {
    try await store.read("read the results of \(runs.count) runs") { db in
      let results = try ResultRecord.filter(
        runs.map(\.description).contains(ResultRecord.Columns.runID)
      ).order(ResultRecord.Columns.position).fetchAll(db)
      return Dictionary(grouping: results, by: \.runID).mapValues { results in
        results.map { (flow: $0.flowID, status: $0.status) }
      }
    }
  }

  public func runs(in project: ProjectID, limit: Int) async throws -> [Run] {
    try await store.read("read \(project)'s runs") { db in
      try RunRecord.filter(RunRecord.Columns.projectID == project.rawValue)
        .order(RunRecord.Columns.startedAt.desc).limit(limit).fetchAll(db).map { try $0.run }
    }
  }

  public func history(
    of flow: FlowID, in project: ProjectID, status: RunResult.Status?, finishedBy: Date?,
    limit: Int
  ) async throws -> [RecordedResult] {
    try await store.read("read \(flow)'s history") { db in
      let inProject = ResultRecord.joining(
        required: ResultRecord.run.filter(RunRecord.Columns.projectID == project.rawValue))
      var request = inProject.filter(ResultRecord.Columns.flowID == flow.rawValue)
      if let status { request = request.filter(ResultRecord.Columns.status == status.rawValue) }
      if let finishedBy {
        // The records store dates as seconds since the reference date, not as GRDB's text.
        request = request.filter(
          ResultRecord.Columns.finishedAt <= finishedBy.timeIntervalSinceReferenceDate)
      }
      return try request.order(
        ResultRecord.Columns.finishedAt.desc, ResultRecord.Columns.id.desc
      ).limit(limit).recorded(db)
    }
  }

  public func latestResults(in project: ProjectID) async throws -> [FlowID: RecordedResult] {
    try await store.read("read \(project)'s latest results") { db in
      // The order is `history`'s: newest first, the later insert breaking a tie.
      let ids = try Int64.fetchAll(
        db,
        sql: """
          SELECT id FROM (
            SELECT result.id, ROW_NUMBER() OVER (
              PARTITION BY result.flow_id ORDER BY result.finished_at DESC, result.id DESC
            ) AS rank
            FROM run_results AS result JOIN runs ON runs.id = result.run_id
            WHERE runs.project_id = ?
          ) WHERE rank = 1
          """,
        arguments: [project.rawValue])
      let latest = try ResultRecord.filter(keys: ids).recorded(db)
      return Dictionary(uniqueKeysWithValues: latest.map { ($0.flowID, $0) })
    }
  }

  public func flowText(_ snapshot: FlowSnapshotID) async throws -> String? {
    try await store.read("read flow snapshot \(snapshot)") { db in
      try FlowSnapshotRecord.fetchOne(db, key: snapshot.rawValue)?.text
    }
  }
}
