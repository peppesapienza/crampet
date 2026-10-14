import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import GRDB

// The index's rows, one GRDB record per table (IndexStore+Schema.swift). They stay in
// Persistence: the domain types they map to know nothing of GRDB.

/// A row of the index, read and written through `Codable`, with the schema's conventions: dates
/// as seconds since the reference date, which round-trip exactly.
protocol IndexRecord: Codable, FetchableRecord, MutablePersistableRecord {}

extension IndexRecord {
  static func databaseDateEncodingStrategy(for column: String) -> DatabaseDateEncodingStrategy {
    .timeIntervalSinceReferenceDate
  }

  static func databaseDateDecodingStrategy(for column: String) -> DatabaseDateDecodingStrategy {
    .timeIntervalSinceReferenceDate
  }
}

struct ProjectRecord: IndexRecord {
  static let databaseTableName = "project"

  enum Columns {
    static let seenAt = Column(CodingKeys.seenAt)
  }

  var id: ProjectID
  var root: String
  var seenAt: Date
}

struct FlowSnapshotRecord: IndexRecord {
  static let databaseTableName = "flowSnapshot"

  enum Columns {
    static let textKey = Column(CodingKeys.textKey)
    static let text = Column(CodingKeys.text)
  }

  var id: Int64?
  var textKey: Int64
  var text: String

  init(text: String) {
    self.textKey = text.lookupKey
    self.text = text
  }

  mutating func didInsert(_ inserted: InsertionSuccess) {
    id = inserted.rowID
  }
}

struct RunRecord: IndexRecord {
  static let databaseTableName = "run"

  enum Columns {
    static let projectID = Column(CodingKeys.projectId)
    static let startedAt = Column(CodingKeys.startedAt)
  }

  var id: RunID
  var projectId: ProjectID
  var sessionId: SessionID
  var status: Run.Status
  var startedAt: Date
  var finishedAt: Date?
  var platform: Platform
  var deviceName: String
  var osName: String
  var osVersion: OSVersion
  var locale: DeviceLocale
  var build: String?
  var gitCommit: String?
  var gitDirty: Bool?
  var startedBy: Run.Trigger
  var environment: String?
  var healMode: Run.HealMode

  init(_ run: Run) {
    let setup = run.setup
    id = run.id
    projectId = run.projectID
    sessionId = run.sessionID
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
    let revision: Run.Revision? =
      if let gitCommit { Run.Revision(commit: gitCommit, isDirty: gitDirty ?? false) } else { nil }
    return Run(
      id: id, projectID: projectId, sessionID: sessionId,
      setup: Run.Setup(
        platform: platform, deviceName: deviceName, osName: osName, osVersion: osVersion,
        locale: locale, build: build, revision: revision, trigger: startedBy,
        environment: environment, healMode: healMode),
      startedAt: startedAt, status: status, finishedAt: finishedAt)
  }
}

struct ResultRecord: IndexRecord {
  static let databaseTableName = "runResult"
  static let run = belongsTo(RunRecord.self)
  static let steps = hasMany(StepRecord.self, key: "steps").order(StepRecord.Columns.position)
  static let calledFlows = hasMany(CalledFlowRecord.self, key: "calledFlows")

  enum Columns {
    static let id = Column(CodingKeys.id)
    static let runID = Column(CodingKeys.runId)
    static let position = Column(CodingKeys.position)
    static let flowID = Column(CodingKeys.flowId)
    static let status = Column(CodingKeys.status)
    static let finishedAt = Column(CodingKeys.finishedAt)
  }

  var id: Int64?
  var runId: RunID
  var position: Int
  var flowId: FlowID
  var flowSnapshotId: FlowSnapshotID
  var status: RunResult.Status
  var durationMs: Int
  var finishedAt: Date
  var stoppedAt: String?
  var errorCode: CrampetError.Code?
  var errorMessage: String?
  var errorHint: String?

  init(_ result: RecordedResult, position: Int) {
    runId = result.runID
    self.position = position
    flowId = result.flowID
    flowSnapshotId = result.version
    status = result.status
    durationMs = result.duration.milliseconds
    finishedAt = result.finishedAt
    stoppedAt = result.stoppedAt?.column
    errorCode = result.error?.code
    errorMessage = result.error?.message
    errorHint = result.error?.hint
  }

  mutating func didInsert(_ inserted: InsertionSuccess) {
    id = inserted.rowID
  }

  /// A result with its called flows and steps, each read for all the selected results at once.
  struct Loaded: Decodable, FetchableRecord {
    var result: ResultRecord
    var steps: [StepRecord]
    var calledFlows: [CalledFlowRecord]

    var recorded: RecordedResult {
      get throws {
        RecordedResult(
          runID: result.runId, flowID: result.flowId, version: result.flowSnapshotId,
          calledVersions: Dictionary(
            uniqueKeysWithValues: calledFlows.map { ($0.flowId, $0.flowSnapshotId) }),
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
  static let databaseTableName = "calledFlow"

  var runResultId: Int64
  var flowId: FlowID
  var flowSnapshotId: FlowSnapshotID
}

struct StepRecord: IndexRecord {
  static let databaseTableName = "stepResult"

  enum Columns {
    static let position = Column(CodingKeys.position)
  }

  var runResultId: Int64
  var position: Int
  var path: String
  var flowId: FlowID
  var status: StepResult.Status
  var durationMs: Int
  /// Stored as JSON.
  var warnings: [StepResult.Warning]
  var errorCode: CrampetError.Code?
  var errorMessage: String?
  var errorHint: String?

  init(_ step: RecordedStep, result: Int64, position: Int) {
    runResultId = result
    self.position = position
    path = step.path.column
    flowId = step.flowID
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
        path: StepPath(column: path), flowID: flowId, status: status,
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
  fileprivate var lookupKey: Int64 {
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
    try record.insert(self)
    return FlowSnapshotID(rawValue: lastInsertedRowID)
  }

  /// `run`'s record, if it's still running: a finished run is immutable. Throws `INVALID_ARGS`
  /// otherwise.
  func runningRun(_ run: RunID) throws -> RunRecord {
    guard let record = try RunRecord.fetchOne(self, key: run.rawValue) else {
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
