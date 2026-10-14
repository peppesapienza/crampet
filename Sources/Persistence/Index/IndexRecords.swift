import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import GRDB

// The index's rows, one GRDB record per table (IndexStore+Schema.swift). They stay in
// Persistence: the domain types they map to know nothing of GRDB.

/// A row of the index, read and written through `Codable`, with the schema's conventions: columns
/// in snake_case (`runResultID` is `run_result_id`); dates as seconds since the reference date,
/// which round-trip exactly. Because columns aren't named like coding keys, `Columns` enums name
/// them as strings.
protocol IndexRecord: Codable, FetchableRecord, MutablePersistableRecord {}

/// A record whose id SQLite assigns as it's inserted.
protocol AutoIncrementedRecord: IndexRecord {
  var id: Int64? { get set }
}

extension AutoIncrementedRecord {
  mutating func didInsert(_ inserted: InsertionSuccess) {
    id = inserted.rowID
  }

  /// Inserts the record and returns the id it got.
  mutating func insertReturningID(_ db: Database) throws -> Int64 {
    try insert(db)
    guard let id else {
      throw CrampetError(code: .storageFailed, message: "\(Self.databaseTableName) got no id.")
    }
    return id
  }
}

extension IndexRecord {
  static var databaseColumnEncodingStrategy: DatabaseColumnEncodingStrategy { .convertToSnakeCase }

  /// `.convertFromSnakeCase` would read `run_id` as `runId`; properties spell it `runID`.
  static var databaseColumnDecodingStrategy: DatabaseColumnDecodingStrategy {
    .custom { column in ColumnKey(column: column) }
  }

  static func databaseDateEncodingStrategy(for column: String) -> DatabaseDateEncodingStrategy {
    .timeIntervalSinceReferenceDate
  }

  static func databaseDateDecodingStrategy(for column: String) -> DatabaseDateDecodingStrategy {
    .timeIntervalSinceReferenceDate
  }
}

/// The coding key of a snake_case column: `run_result_id` is `runResultID`, `id` stays `id`.
private struct ColumnKey: CodingKey {
  let stringValue: String
  var intValue: Int? { nil }

  init(column: String) {
    let words = column.split(separator: "_").map(String.init)
    let rest = words.dropFirst().map {
      $0 == "id" ? "ID" : $0.prefix(1).uppercased() + $0.dropFirst()
    }
    stringValue = (words.first ?? "") + rest.joined()
  }

  init?(stringValue: String) {
    self.stringValue = stringValue
  }

  init?(intValue: Int) {
    nil
  }
}

struct ProjectRecord: IndexRecord {
  static let databaseTableName = "projects"

  enum Columns {
    static let seenAt = Column("seen_at")
  }

  let id: ProjectID
  let root: String
  let seenAt: Date
}

struct FlowSnapshotRecord: AutoIncrementedRecord {
  static let databaseTableName = "flow_snapshots"

  enum Columns {
    static let textKey = Column("text_key")
    static let text = Column("text")
  }

  var id: Int64?
  let textKey: Int64
  let text: String

  init(text: String) {
    self.textKey = text.lookupKey
    self.text = text
  }
}

struct RunRecord: IndexRecord {
  static let databaseTableName = "runs"

  enum Columns {
    static let projectID = Column("project_id")
    static let startedAt = Column("started_at")
  }

  let id: RunID
  let projectID: ProjectID
  let sessionID: SessionID
  var status: Run.Status
  let startedAt: Date
  var finishedAt: Date?
  let platform: Platform
  let deviceName: String
  let osName: String
  let osVersion: OSVersion
  let locale: DeviceLocale
  let build: String?
  let gitCommit: String?
  let gitDirty: Bool?
  let startedBy: Run.Trigger
  let environment: String?
  let healMode: Run.HealMode

  init(_ run: Run) {
    let setup = run.setup
    id = run.id
    projectID = run.projectID
    sessionID = run.sessionID
    status = run.status
    startedAt = run.startedAt
    finishedAt = run.finishedAt
    platform = setup.platform
    deviceName = setup.deviceName
    osName = setup.osName
    osVersion = setup.osVersion
    locale = setup.locale
    build = setup.build
    gitCommit = setup.revision?.commit
    gitDirty = setup.revision?.isDirty
    startedBy = setup.trigger
    environment = setup.environment
    healMode = setup.healMode
  }

  var run: Run {
    get throws {
      let revision: Run.Revision? =
        switch (gitCommit, gitDirty) {
        case (nil, nil): nil
        case (let commit?, let isDirty?): Run.Revision(commit: commit, isDirty: isDirty)
        default:
          throw CrampetError(
            code: .storageFailed, message: "Run \(id) has only half of its git revision.",
            hint: "The index can be rebuilt from the sessions' event logs.")
        }
      return Run(
        id: id, projectID: projectID, sessionID: sessionID,
        setup: Run.Setup(
          platform: platform, deviceName: deviceName, osName: osName, osVersion: osVersion,
          locale: locale, build: build, revision: revision, trigger: startedBy,
          environment: environment, healMode: healMode),
        startedAt: startedAt, status: status, finishedAt: finishedAt)
    }
  }
}

struct ResultRecord: AutoIncrementedRecord {
  static let databaseTableName = "run_results"
  static let run = belongsTo(RunRecord.self)
  static let steps = hasMany(StepRecord.self, key: "steps").order(StepRecord.Columns.position)
  static let calledFlows = hasMany(CalledFlowRecord.self, key: "calledFlows")

  enum Columns {
    static let id = Column("id")
    static let runID = Column("run_id")
    static let position = Column("position")
    static let flowID = Column("flow_id")
    static let status = Column("status")
    static let finishedAt = Column("finished_at")
  }

  var id: Int64?
  let runID: RunID
  let position: Int
  let flowID: FlowID
  let flowSnapshotID: FlowSnapshotID
  let status: RunResult.Status
  let durationMs: Int
  let finishedAt: Date
  let stoppedAt: String?
  let errorCode: CrampetError.Code?
  let errorMessage: String?
  let errorHint: String?

  init(_ result: RecordedResult, position: Int) {
    runID = result.runID
    self.position = position
    flowID = result.flowID
    flowSnapshotID = result.version
    status = result.status
    durationMs = result.duration.milliseconds
    finishedAt = result.finishedAt
    stoppedAt = result.stoppedAt?.column
    errorCode = result.error?.code
    errorMessage = result.error?.message
    errorHint = result.error?.hint
  }

  /// A result with its called flows and steps, each read for all the selected results at once.
  struct Loaded: Decodable, FetchableRecord {
    var result: ResultRecord
    var steps: [StepRecord]
    var calledFlows: [CalledFlowRecord]

    var recorded: RecordedResult {
      get throws {
        RecordedResult(
          runID: result.runID, flowID: result.flowID, version: result.flowSnapshotID,
          calledVersions: Dictionary(
            uniqueKeysWithValues: calledFlows.map { ($0.flowID, $0.flowSnapshotID) }),
          status: result.status, duration: .milliseconds(result.durationMs),
          finishedAt: result.finishedAt, stoppedAt: result.stoppedAt.map(StepPath.init(column:)),
          error: try CrampetError(
            code: result.errorCode, message: result.errorMessage, hint: result.errorHint),
          steps: try steps.map { try $0.recorded })
      }
    }
  }
}

extension QueryInterfaceRequest<ResultRecord> {
  /// The results this request selects, with their called flows and steps.
  func recorded(_ db: Database) throws -> [RecordedResult] {
    try including(all: ResultRecord.calledFlows).including(all: ResultRecord.steps)
      .asRequest(of: ResultRecord.Loaded.self).fetchAll(db).map { try $0.recorded }
  }
}

struct CalledFlowRecord: IndexRecord {
  static let databaseTableName = "called_flows"

  let runResultID: Int64
  let flowID: FlowID
  let flowSnapshotID: FlowSnapshotID
}

struct StepRecord: IndexRecord {
  static let databaseTableName = "step_results"

  enum Columns {
    static let position = Column("position")
  }

  let runResultID: Int64
  let position: Int
  let path: String
  let flowID: FlowID
  let status: StepResult.Status
  let durationMs: Int
  /// Stored as JSON.
  let warnings: [StepResult.Warning]
  let errorCode: CrampetError.Code?
  let errorMessage: String?
  let errorHint: String?

  init(_ step: RecordedStep, result: Int64, position: Int) {
    runResultID = result
    self.position = position
    path = step.path.column
    flowID = step.flowID
    status = step.status
    durationMs = step.duration.milliseconds
    warnings = step.warnings
    errorCode = step.error?.code
    errorMessage = step.error?.message
    errorHint = step.error?.hint
  }

  var recorded: RecordedStep {
    get throws {
      RecordedStep(
        path: StepPath(column: path), flowID: flowID, status: status,
        duration: .milliseconds(durationMs), warnings: warnings,
        error: try CrampetError(code: errorCode, message: errorMessage, hint: errorHint))
    }
  }
}

extension CrampetError {
  /// An error from its stored columns; `nil` without a code.
  fileprivate init?(code: Code?, message: String?, hint: String?) throws {
    guard let code else { return nil }
    guard let message else {
      throw CrampetError(
        code: .storageFailed, message: "A stored \(code.rawValue) error has no message.",
        hint: "The index can be rebuilt from the sessions' event logs.")
    }
    self.init(code: code, message: message, hint: hint)
  }
}

extension StepPath {
  /// Step ids joined by `/`; empty for preconditions (a step may be called `preconditions`).
  fileprivate var column: String { ids.map(\.rawValue).joined(separator: "/") }

  fileprivate init(column: String) {
    self.init(column.split(separator: "/").map { Step.ID(rawValue: String($0)) })
  }
}

extension Duration {
  /// The duration as the index keeps it: whole milliseconds.
  var indexPrecision: Duration { .milliseconds(milliseconds) }
}

extension String {
  /// FNV-1a (64-bit) of the UTF-8 bytes: the same in every process and on every machine, unlike
  /// `Hasher`, so it can be stored. It only narrows the lookup of a flow snapshot; texts are still
  /// compared whole, so a collision costs nothing (D23).
  var lookupKey: Int64 {
    var hash: UInt64 = 0xcbf2_9ce4_8422_2325
    for byte in utf8 {
      hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01b3
    }
    return Int64(bitPattern: hash)
  }
}

extension Database {
  /// The version of a canonical flow text: its snapshot, stored the first time it's seen (D23).
  /// The write transaction is `IMMEDIATE`, so no other writer can store the text in between.
  func snapshot(of text: String) throws -> FlowSnapshotID {
    var record = FlowSnapshotRecord(text: text)
    let stored = try FlowSnapshotRecord.filter(
      FlowSnapshotRecord.Columns.textKey == record.textKey
        && FlowSnapshotRecord.Columns.text == text
    ).fetchOne(self)
    if let id = stored?.id {
      return FlowSnapshotID(rawValue: id)
    }
    return FlowSnapshotID(rawValue: try record.insertReturningID(self))
  }

  /// `run`'s record, if it's still running: a finished run is immutable. Throws `INVALID_ARGS`
  /// otherwise.
  func runningRun(_ run: RunID) throws -> RunRecord {
    guard let record = try RunRecord.fetchOne(self, key: run.description) else {
      throw CrampetError(code: .invalidArguments, message: "No run \(run) in the index.")
    }
    guard record.status == .running else {
      throw CrampetError(
        code: .invalidArguments,
        message: "Run \(run) has finished (\(record.status.rawValue)); it can't change.")
    }
    return record
  }
}
