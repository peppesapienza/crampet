//! Heals in the index, and their proposals and decisions in the sessions' folders (ADR-0021).

use std::fs;
use std::path::Path;

use async_trait::async_trait;
use crampet_healing::{Decision, HealProposal, HealRecord, HealRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId, RunId, SessionId};
use rusqlite::{OptionalExtension, Row};

use super::IndexStore;
use super::records::{Seconds, raw};
use super::runs::{column, conversion, uuid_error};
use crate::sessions::{SessionFolder, SessionStore};
use crate::write_atomically;

const COLUMNS: &str =
    "id, project_id, run_id, flow_id, started_at, state, class, cost_usd, decision";

/// The `HealRepository`: a row in `heals` for each session, and `proposal.json` and
/// `decision.json` in its folder. Their strings arrive redacted (boundary 7).
#[derive(Debug, Clone)]
pub struct SqliteHealRepository {
    store: IndexStore,
    sessions: SessionStore,
}

impl SqliteHealRepository {
    pub fn new(store: IndexStore, sessions: SessionStore) -> Self {
        Self { store, sessions }
    }

    fn folder(&self, heal: &HealRecord) -> SessionFolder {
        self.sessions.folder(&heal.id, &heal.project_id)
    }
}

#[async_trait]
impl HealRepository for SqliteHealRepository {
    async fn insert(&self, heal: &HealRecord) -> Result<(), CrampetError> {
        let heal = heal.clone();
        self.store
            .write(format!("record heal {}", heal.id), move |transaction| {
                transaction.execute(
                    &format!("INSERT INTO heals ({COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"),
                    rusqlite::params![
                        heal.id.to_string(),
                        heal.project_id.as_str(),
                        heal.run_id.to_string(),
                        heal.flow_id.as_str(),
                        Seconds::from(heal.started_at),
                        raw(&heal.state),
                        heal.class.as_ref().map(raw),
                        heal.cost_usd,
                        heal.decision.as_ref().map(raw),
                    ],
                )?;
                Ok(())
            })
            .await
    }

    async fn finish(
        &self,
        heal: &HealRecord,
        proposal: Option<&HealProposal>,
    ) -> Result<(), CrampetError> {
        // The file first: a row that says `proposed` has one.
        if let Some(proposal) = proposal {
            let path = self.folder(heal).proposal();
            if path.exists() {
                return Err(CrampetError::new(
                    Code::InvalidArguments,
                    format!("Heal {} already has a proposal", heal.id),
                ));
            }
            write_json(&path, proposal)?;
        }
        let heal = heal.clone();
        self.store
            .write(format!("finish heal {}", heal.id), move |transaction| {
                let changed = transaction.execute(
                    "UPDATE heals SET state = ?, class = ?, cost_usd = ? WHERE id = ?",
                    rusqlite::params![
                        raw(&heal.state),
                        heal.class.as_ref().map(raw),
                        heal.cost_usd,
                        heal.id.to_string(),
                    ],
                )?;
                if changed == 0 {
                    return Err(CrampetError::new(
                        Code::InvalidArguments,
                        format!("There's no heal {}", heal.id),
                    )
                    .into());
                }
                Ok(())
            })
            .await
    }

    async fn heals(&self, project: &ProjectId) -> Result<Vec<HealRecord>, CrampetError> {
        let project = project.clone();
        self.store
            .read(format!("read {project}'s heals"), move |connection| {
                let mut statement = connection.prepare(&format!(
                    "SELECT {COLUMNS} FROM heals WHERE project_id = ? ORDER BY started_at DESC"
                ))?;
                let rows = statement.query_map([project.as_str()], record)?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .await
    }

    async fn heal(&self, id: &SessionId) -> Result<Option<HealRecord>, CrampetError> {
        let id = *id;
        self.store
            .read(format!("read heal {id}"), move |connection| {
                Ok(connection
                    .query_row(
                        &format!("SELECT {COLUMNS} FROM heals WHERE id = ?"),
                        [id.to_string()],
                        record,
                    )
                    .optional()?)
            })
            .await
    }

    async fn proposal(&self, id: &SessionId) -> Result<Option<HealProposal>, CrampetError> {
        let Some(heal) = self.heal(id).await? else {
            return Ok(None);
        };
        if heal.state != crampet_healing::session::State::Proposed {
            return Ok(None);
        }
        let path = self.folder(&heal).proposal();
        let unreadable = |reason: String| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read the proposal {}: {reason}", path.display()),
            )
        };
        let data = fs::read(&path).map_err(|error| unreadable(error.to_string()))?;
        serde_json::from_slice(&data)
            .map(Some)
            .map_err(|error| unreadable(error.to_string()))
    }

    async fn decide(&self, id: &SessionId, decision: Decision) -> Result<(), CrampetError> {
        let Some(heal) = self.heal(id).await? else {
            return Err(undecidable(id));
        };
        let path = self.folder(&heal).decision();
        let id = heal.id;
        // The row is the once: `IMMEDIATE` transactions of every process take turns, and a
        // decision whose file can't be written is rolled back.
        self.store
            .write(format!("decide heal {id}"), move |transaction| {
                let changed = transaction.execute(
                    "UPDATE heals SET decision = ? \
                     WHERE id = ? AND state = 'proposed' AND decision IS NULL",
                    (raw(&decision), id.to_string()),
                )?;
                if changed == 0 {
                    return Err(undecidable(&id).into());
                }
                write_json(&path, &serde_json::json!({ "decision": decision }))?;
                Ok(())
            })
            .await
    }
}

#[track_caller]
fn undecidable(id: &SessionId) -> CrampetError {
    CrampetError::new(
        Code::InvalidArguments,
        format!("Heal {id} has no proposal, or it's already decided"),
    )
}

#[track_caller]
fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), CrampetError> {
    let unwritten = |reason: String| {
        CrampetError::new(
            Code::StorageFailed,
            format!("Couldn't write {}: {reason}", path.display()),
        )
    };
    let data = serde_json::to_vec_pretty(value).map_err(|error| unwritten(error.to_string()))?;
    write_atomically(path, &data).map_err(|error| unwritten(error.to_string()))
}

fn record(row: &Row<'_>) -> rusqlite::Result<HealRecord> {
    let id: String = row.get(0)?;
    let run: String = row.get(2)?;
    let optional = |index| row.get::<_, Option<String>>(index);
    Ok(HealRecord {
        id: SessionId::parse(&id).ok_or_else(|| conversion(0, uuid_error(&id)))?,
        project_id: ProjectId::new(row.get::<_, String>(1)?),
        run_id: RunId::parse(&run).ok_or_else(|| conversion(2, uuid_error(&run)))?,
        flow_id: FlowId::new(row.get::<_, String>(3)?),
        started_at: row.get::<_, Seconds>(4)?.into(),
        state: column(row, 5)?,
        class: optional(6)?.map(|_| column(row, 6)).transpose()?,
        cost_usd: row.get(7)?,
        decision: optional(8)?.map(|_| column(row, 8)).transpose()?,
    })
}
