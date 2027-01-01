//! Run history in the index.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_execution::{
    HealMode, RecordedResult, RecordedStep, Revision, Run, RunRepository, RunResult,
    RunResultStatus, RunSetup, RunStatus, StepPath, Trigger,
};
use crampet_primitives::error::Code;
use crampet_primitives::json::{self, Slashes};
use crampet_primitives::{CrampetError, FlowId, FlowSnapshotId, ProjectId, RunId, SessionId};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params_from_iter};

use super::records::{
    Seconds, from_milliseconds, from_raw, index_precision, milliseconds, raw, running_run,
    snapshot, stored_error,
};
use super::{Failure, IndexStore};

/// Run history in the index (`crampet.sqlite`). Each result is written in one transaction with
/// its steps and the versions of every flow that ran; each distinct flow text is stored once
/// (D23).
#[derive(Debug, Clone)]
pub struct SqliteRunRepository {
    store: IndexStore,
}

impl SqliteRunRepository {
    pub fn new(store: IndexStore) -> Self {
        Self { store }
    }

    /// Each run's flows that have a result, with their status, in the order they ran: what a list
    /// of runs says of each without reading its steps. A retried flow is there once, with its last
    /// attempt's status, or the failure before it when a retry couldn't go on (D85).
    pub async fn statuses(
        &self,
        runs: &[RunId],
    ) -> Result<HashMap<RunId, Vec<(FlowId, RunResultStatus)>>, CrampetError> {
        let runs: Vec<RunId> = runs.to_vec();
        self.store
            .read(
                format!("read the results of {} runs", runs.len()),
                move |connection| {
                    let mut statuses: HashMap<RunId, Vec<(FlowId, RunResultStatus)>> =
                        HashMap::new();
                    let mut statement = connection.prepare(
                        "SELECT flow_id, status FROM run_results WHERE run_id = ? \
                         ORDER BY position",
                    )?;
                    for run in runs {
                        let rows = statement.query_map([run.to_string()], |row| {
                            Ok((
                                FlowId::new(row.get::<_, String>(0)?),
                                from_raw::<RunResultStatus>(&row.get::<_, String>(1)?)
                                    .map_err(|e| conversion(1, e))?,
                            ))
                        })?;
                        let mut results: Vec<(FlowId, RunResultStatus)> = Vec::new();
                        for row in rows {
                            let (flow, status) = row?;
                            match results.iter_mut().find(|(known, _)| *known == flow) {
                                Some(_) if status == RunResultStatus::Error => {}
                                Some((_, known)) => *known = status,
                                None => results.push((flow, status)),
                            }
                        }
                        if !results.is_empty() {
                            statuses.insert(run, results);
                        }
                    }
                    Ok(statuses)
                },
            )
            .await
    }
}

const RUN_COLUMNS: &str = "id, project_id, session_id, status, started_at, finished_at, \
    platform, device_name, os_name, os_version, locale, build, git_commit, git_dirty, \
    started_by, environment, heal_mode";

const RESULT_COLUMNS: &str = "result.id, result.run_id, result.flow_id, \
    result.flow_snapshot_id, result.status, result.duration_ms, result.finished_at, \
    result.stopped_at, result.error_code, result.error_message, result.error_hint";

#[async_trait]
impl RunRepository for SqliteRunRepository {
    async fn insert(&self, run: &Run) -> Result<(), CrampetError> {
        if (run.status == RunStatus::Running) != run.finished_at.is_none() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "Run {} is {}, but its finish time disagrees.",
                    run.id,
                    raw(&run.status)
                ),
            )
            .with_hint("A running run has no finish time; a finished one has one."));
        }
        let run = run.clone();
        self.store
            .write(format!("record run {}", run.id), move |transaction| {
                let setup = &run.setup;
                transaction.execute(
                    &format!(
                        "INSERT INTO runs ({RUN_COLUMNS}) \
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
                    ),
                    rusqlite::params![
                        run.id.to_string(),
                        run.project_id.as_str(),
                        run.session_id.to_string(),
                        raw(&run.status),
                        Seconds::from(run.started_at),
                        run.finished_at.map(Seconds::from),
                        raw(&setup.platform),
                        setup.device_name,
                        setup.os_name,
                        raw(&setup.os_version),
                        raw(&setup.locale),
                        setup.build,
                        setup.revision.as_ref().map(|revision| &revision.commit),
                        setup.revision.as_ref().map(|revision| revision.is_dirty),
                        raw(&setup.trigger),
                        setup.environment,
                        raw(&setup.heal_mode),
                    ],
                )?;
                Ok(())
            })
            .await
    }

    async fn append(
        &self,
        result: &RunResult,
        flows: &HashMap<FlowId, String>,
        finished_at: SystemTime,
        run: &RunId,
    ) -> Result<RecordedResult, CrampetError> {
        let text = |flow: &FlowId| {
            flows.get(flow).cloned().ok_or_else(|| {
                CrampetError::new(
                    Code::InvalidArguments,
                    format!(
                        "No canonical text for flow {flow}, which ran in {}'s result.",
                        result.flow_id
                    ),
                )
            })
        };
        let own_text = text(&result.flow_id)?;
        let called_texts = result
            .flows_that_ran()
            .into_iter()
            .skip(1)
            .map(|flow| text(&flow).map(|text| (flow, text)))
            .collect::<Result<Vec<_>, _>>()?;
        let (result, run) = (result.clone(), *run);
        self.store
            .write(
                format!("record {}'s result in run {run}", result.flow_id),
                move |transaction| {
                    running_run(transaction, &run)?;
                    let mut called_versions = HashMap::new();
                    let version = snapshot(transaction, &own_text)?;
                    for (flow, text) in &called_texts {
                        called_versions.insert(flow.clone(), snapshot(transaction, text)?);
                    }
                    let recorded = RecordedResult {
                        run_id: run,
                        flow_id: result.flow_id.clone(),
                        version,
                        called_versions,
                        status: result.status,
                        duration: from_milliseconds(milliseconds(result.duration)),
                        finished_at: index_precision(finished_at),
                        stopped_at: result.divergence.as_ref().map(|d| d.path.clone()),
                        error: result.divergence.as_ref().map(|d| d.error.clone()),
                        steps: result
                            .steps
                            .iter()
                            .map(|step| RecordedStep {
                                path: step.path.clone(),
                                flow_id: step.flow_id.clone(),
                                status: step.status,
                                duration: from_milliseconds(milliseconds(step.duration)),
                                warnings: step.warnings.clone(),
                                error: step.error.clone(),
                            })
                            .collect(),
                    };

                    insert_result(transaction, &recorded)?;
                    Ok(recorded)
                },
            )
            .await
    }

    async fn finish(
        &self,
        run: &RunId,
        status: RunStatus,
        at: SystemTime,
    ) -> Result<(), CrampetError> {
        if status == RunStatus::Running {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Run {run} can't finish as running."),
            ));
        }
        let run = *run;
        self.store
            .write(format!("finish run {run}"), move |transaction| {
                running_run(transaction, &run)?;
                transaction.execute(
                    "UPDATE runs SET status = ?, finished_at = ? WHERE id = ?",
                    (raw(&status), Seconds::from(at), run.to_string()),
                )?;
                Ok(())
            })
            .await
    }

    async fn run(&self, id: &RunId) -> Result<Option<Run>, CrampetError> {
        let id = *id;
        self.store
            .read(format!("read run {id}"), move |connection| {
                one_run(connection, "id", &id.to_string())
            })
            .await
    }

    async fn run_in_session(&self, session: &SessionId) -> Result<Option<Run>, CrampetError> {
        let session = *session;
        self.store
            .read(
                format!("read the run of session {session}"),
                move |connection| one_run(connection, "session_id", &session.to_string()),
            )
            .await
    }

    async fn results(&self, run: &RunId) -> Result<Vec<RecordedResult>, CrampetError> {
        let run = *run;
        self.store
            .read(format!("read run {run}'s results"), move |connection| {
                recorded(
                    connection,
                    &format!(
                        "SELECT {RESULT_COLUMNS} FROM run_results AS result \
                         WHERE result.run_id = ? ORDER BY result.position"
                    ),
                    &[run.to_string().into()],
                )
            })
            .await
    }

    async fn runs(&self, project: &ProjectId, limit: usize) -> Result<Vec<Run>, CrampetError> {
        let project = project.clone();
        self.store
            .read(format!("read {project}'s runs"), move |connection| {
                let mut statement = connection.prepare(&format!(
                    "SELECT {RUN_COLUMNS} FROM runs WHERE project_id = ? \
                     ORDER BY started_at DESC LIMIT ?"
                ))?;
                let rows = statement.query_map(
                    (project.as_str(), i64::try_from(limit).unwrap_or(i64::MAX)),
                    |row| Ok(run_row(row)),
                )?;
                let mut runs = Vec::new();
                for row in rows {
                    runs.push(row??);
                }
                Ok(runs)
            })
            .await
    }

    async fn history(
        &self,
        flow: &FlowId,
        project: &ProjectId,
        status: Option<RunResultStatus>,
        finished_by: Option<SystemTime>,
        limit: usize,
    ) -> Result<Vec<RecordedResult>, CrampetError> {
        let (flow, project) = (flow.clone(), project.clone());
        self.store
            .read(format!("read {flow}'s history"), move |connection| {
                let mut sql = format!(
                    "SELECT {RESULT_COLUMNS} FROM run_results AS result \
                     JOIN runs ON runs.id = result.run_id \
                     WHERE runs.project_id = ? AND result.flow_id = ?"
                );
                let mut arguments: Vec<rusqlite::types::Value> = vec![
                    project.as_str().to_owned().into(),
                    flow.as_str().to_owned().into(),
                ];
                if let Some(status) = status {
                    let flaky =
                        (status == RunResultStatus::Passed).then_some(RunResultStatus::Flaky);
                    let statuses: Vec<_> = [Some(status), flaky].into_iter().flatten().collect();
                    let slots = vec!["?"; statuses.len()].join(", ");
                    let _ = write!(sql, " AND result.status IN ({slots})");
                    arguments.extend(statuses.iter().map(|status| raw(status).into()));
                }
                if let Some(finished_by) = finished_by {
                    sql += " AND result.finished_at <= ?";
                    arguments.push(Seconds::from(finished_by).0.into());
                }
                sql += " ORDER BY result.finished_at DESC, result.id DESC LIMIT ?";
                arguments.push(i64::try_from(limit).unwrap_or(i64::MAX).into());
                recorded(connection, &sql, &arguments)
            })
            .await
    }

    async fn latest_results(
        &self,
        project: &ProjectId,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        let project = project.clone();
        self.store
            .read(format!("read {project}'s latest results"), move |connection| {
                // The order is `history`'s: newest first, the later insert breaking a tie.
                let latest = recorded(
                    connection,
                    &format!(
                        "SELECT {RESULT_COLUMNS} FROM run_results AS result WHERE result.id IN (\
                         SELECT id FROM (\
                           SELECT result.id, ROW_NUMBER() OVER (\
                             PARTITION BY result.flow_id \
                             ORDER BY result.finished_at DESC, result.id DESC\
                           ) AS rank \
                           FROM run_results AS result JOIN runs ON runs.id = result.run_id \
                           WHERE runs.project_id = ?\
                         ) WHERE rank = 1)"
                    ),
                    &[project.as_str().to_owned().into()],
                )?;
                Ok(latest
                    .into_iter()
                    .map(|result| (result.flow_id.clone(), result))
                    .collect())
            })
            .await
    }

    async fn flow_text(&self, snapshot: FlowSnapshotId) -> Result<Option<String>, CrampetError> {
        self.store
            .read(
                format!("read flow snapshot {snapshot}"),
                move |connection| {
                    Ok(connection
                        .query_row(
                            "SELECT text FROM flow_snapshots WHERE id = ?",
                            [snapshot.0],
                            |row| row.get(0),
                        )
                        .optional()?)
                },
            )
            .await
    }
}

/// Writes `recorded` after the run's earlier results, with its called flows and steps.
fn insert_result(transaction: &Transaction<'_>, recorded: &RecordedResult) -> Result<(), Failure> {
    let run = recorded.run_id;
    let last: Option<i64> = transaction.query_row(
        "SELECT MAX(position) FROM run_results WHERE run_id = ?",
        [run.to_string()],
        |row| row.get(0),
    )?;
    let error = recorded.error.as_ref();
    transaction.execute(
        "INSERT INTO run_results (run_id, position, flow_id, flow_snapshot_id, \
             status, duration_ms, finished_at, stopped_at, error_code, \
             error_message, error_hint) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rusqlite::params![
            run.to_string(),
            last.map_or(0, |last| last + 1),
            recorded.flow_id.as_str(),
            recorded.version.0,
            raw(&recorded.status),
            milliseconds(recorded.duration),
            Seconds::from(recorded.finished_at),
            recorded.stopped_at.as_ref().map(StepPath::raw_value),
            error.map(|error| error.code.to_string()),
            error.map(|error| &error.message),
            error.and_then(|error| error.hint.as_ref()),
        ],
    )?;
    let id = transaction.last_insert_rowid();
    for (flow, version) in &recorded.called_versions {
        transaction.execute(
            "INSERT INTO called_flows (run_result_id, flow_id, \
                 flow_snapshot_id) VALUES (?, ?, ?)",
            (id, flow.as_str(), version.0),
        )?;
    }
    for (position, step) in recorded.steps.iter().enumerate() {
        let warnings = json::to_string(&step.warnings, Slashes::Escaped).map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!("Couldn't encode the warnings of {}: {error}", step.path),
            )
        })?;
        let error = step.error.as_ref();
        transaction.execute(
            "INSERT INTO step_results (run_result_id, position, path, flow_id, \
                 status, duration_ms, warnings, error_code, error_message, \
                 error_hint) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                id,
                i64::try_from(position).unwrap_or(i64::MAX),
                step.path.raw_value(),
                step.flow_id.as_str(),
                raw(&step.status),
                milliseconds(step.duration),
                warnings,
                error.map(|error| error.code.to_string()),
                error.map(|error| &error.message),
                error.and_then(|error| error.hint.as_ref()),
            ],
        )?;
    }
    Ok(())
}

pub(super) fn conversion(
    column: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(error))
}

pub(super) fn column<T: serde::de::DeserializeOwned>(
    row: &Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    from_raw(&row.get::<_, String>(index)?).map_err(|error| conversion(index, error))
}

fn one_run(connection: &Connection, key: &str, value: &str) -> Result<Option<Run>, Failure> {
    let row = connection
        .query_row(
            &format!("SELECT {RUN_COLUMNS} FROM runs WHERE {key} = ?"),
            [value],
            |row| Ok(run_row(row)),
        )
        .optional()?;
    row.transpose()
}

/// A run from its row; `Err(Failure)` for a run the index holds half of.
fn run_row(row: &Row<'_>) -> Result<Run, Failure> {
    let id: String = row.get(0)?;
    let run_id = RunId::parse(&id).ok_or_else(|| conversion(0, uuid_error(&id)))?;
    let session: String = row.get(2)?;
    let session_id =
        SessionId::parse(&session).ok_or_else(|| conversion(2, uuid_error(&session)))?;
    let revision = match (
        row.get::<_, Option<String>>(12)?,
        row.get::<_, Option<bool>>(13)?,
    ) {
        (None, None) => None,
        (Some(commit), Some(is_dirty)) => Some(Revision { commit, is_dirty }),
        _ => {
            return Err(CrampetError::new(
                Code::StorageFailed,
                format!("Run {run_id} has only half of its git revision."),
            )
            .with_hint("The index can be rebuilt from the sessions' event logs.")
            .into());
        }
    };
    Ok(Run {
        id: run_id,
        project_id: ProjectId::new(row.get::<_, String>(1)?),
        session_id,
        setup: RunSetup {
            platform: column(row, 6)?,
            device_name: row.get(7)?,
            os_name: row.get(8)?,
            os_version: column(row, 9)?,
            locale: column(row, 10)?,
            services_off: std::collections::BTreeSet::new(),
            build: row.get(11)?,
            revision,
            trigger: column::<Trigger>(row, 14)?,
            environment: row.get(15)?,
            heal_mode: column::<HealMode>(row, 16)?,
        },
        started_at: row.get::<_, Seconds>(4)?.into(),
        status: column(row, 3)?,
        finished_at: row.get::<_, Option<Seconds>>(5)?.map(Into::into),
    })
}

pub(super) fn uuid_error(raw: &str) -> std::io::Error {
    std::io::Error::other(format!("`{raw}` isn't a UUID"))
}

/// The results `sql` selects (`RESULT_COLUMNS`), each with its called flows and steps.
fn recorded(
    connection: &Connection,
    sql: &str,
    arguments: &[rusqlite::types::Value],
) -> Result<Vec<RecordedResult>, Failure> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(params_from_iter(arguments), |row| {
        let id: i64 = row.get(0)?;
        let run: String = row.get(1)?;
        Ok((
            id,
            RunId::parse(&run).ok_or_else(|| conversion(1, uuid_error(&run)))?,
            FlowId::new(row.get::<_, String>(2)?),
            FlowSnapshotId(row.get(3)?),
            column::<RunResultStatus>(row, 4)?,
            from_milliseconds(row.get(5)?),
            SystemTime::from(row.get::<_, Seconds>(6)?),
            row.get::<_, Option<String>>(7)?,
            (
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
            ),
        ))
    })?;
    let mut results = Vec::new();
    for row in rows {
        let (id, run_id, flow_id, version, status, duration, finished_at, stopped_at, error) = row?;
        results.push(RecordedResult {
            run_id,
            flow_id,
            version,
            called_versions: called_versions(connection, id)?,
            status,
            duration,
            finished_at,
            stopped_at: stopped_at.as_deref().map(StepPath::from_raw),
            error: stored_error(error.0, error.1, error.2)?,
            steps: steps(connection, id)?,
        });
    }
    Ok(results)
}

fn called_versions(
    connection: &Connection,
    result: i64,
) -> Result<HashMap<FlowId, FlowSnapshotId>, Failure> {
    let mut statement = connection.prepare_cached(
        "SELECT flow_id, flow_snapshot_id FROM called_flows WHERE run_result_id = ?",
    )?;
    let rows = statement.query_map([result], |row| {
        Ok((
            FlowId::new(row.get::<_, String>(0)?),
            FlowSnapshotId(row.get(1)?),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn steps(connection: &Connection, result: i64) -> Result<Vec<RecordedStep>, Failure> {
    let mut statement = connection.prepare_cached(
        "SELECT path, flow_id, status, duration_ms, warnings, error_code, error_message, \
         error_hint FROM step_results WHERE run_result_id = ? ORDER BY position",
    )?;
    let rows = statement.query_map([result], |row| {
        let warnings: String = row.get(4)?;
        Ok((
            StepPath::from_raw(&row.get::<_, String>(0)?),
            FlowId::new(row.get::<_, String>(1)?),
            column(row, 2)?,
            from_milliseconds(row.get(3)?),
            serde_json::from_str(&warnings).map_err(|error| conversion(4, error))?,
            (
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
            ),
        ))
    })?;
    let mut steps = Vec::new();
    for row in rows {
        let (path, flow_id, status, duration, warnings, error) = row?;
        steps.push(RecordedStep {
            path,
            flow_id,
            status,
            duration,
            warnings,
            error: stored_error(error.0, error.1, error.2)?,
        });
    }
    Ok(steps)
}
