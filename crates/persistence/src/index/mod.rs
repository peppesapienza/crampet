//! `crampet.sqlite`, the index (D37).

mod ffi;
mod heals;
mod projects;
mod records;
mod runs;
mod schema;

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use tracing::debug;

pub use heals::SqliteHealRepository;
pub use projects::SqliteProjectRepository;
pub use records::lookup_key;
pub use runs::SqliteRunRepository;

/// `crampet.sqlite`: the index of projects, runs, their results, the flow versions that ran and
/// heals (docs/02-architecture.md §5). It can be rebuilt from the sessions' folders (D37), so
/// it's never the only copy of anything.
///
/// One file per machine, shared by the app and the CLI: WAL mode, so readers never wait, and `IMMEDIATE` write transactions that take the
/// lock before reading, waiting up to `BUSY_TIMEOUT` for another process's write instead of
/// failing on a lock upgrade. Only Engine writes, through the repositories.
#[derive(Clone)]
pub struct IndexStore {
    location: String,
    // One connection: GRDB's pool let readers run beside the writer in one process, which this
    // gives up for simplicity; across processes WAL still lets them.
    connection: Arc<Mutex<Connection>>,
}

/// How long a write waits for another process's write to finish.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Why an index operation failed: SQLite, or a rule of the index itself.
#[derive(Debug)]
pub enum Failure {
    Sqlite(rusqlite::Error),
    Crampet(CrampetError),
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl From<CrampetError> for Failure {
    fn from(error: CrampetError) -> Self {
        Self::Crampet(error)
    }
}

impl IndexStore {
    /// Opens the store at `path`, creating it and its folder if needed, and migrates it.
    pub fn open(path: &Path) -> Result<Self, CrampetError> {
        Self::opening(&path.display().to_string(), || {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let connection = Connection::open(path).map_err(|error| error.to_string())?;
            connection
                .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))
                .map_err(|error| error.to_string())?;
            ffi::persist_wal(&connection).map_err(|error| error.to_string())?;
            Ok(connection)
        })
    }

    /// An empty store in memory, for tests.
    pub fn in_memory() -> Result<Self, CrampetError> {
        Self::opening("memory", || {
            Connection::open_in_memory().map_err(|error| error.to_string())
        })
    }

    /// Opens the store with `open` and migrates it; any failure is `STORAGE_FAILED`.
    fn opening(
        location: &str,
        open: impl FnOnce() -> Result<Connection, String>,
    ) -> Result<Self, CrampetError> {
        let connection = open().and_then(|mut connection| {
            configure(&connection).map_err(|error| error.to_string())?;
            migrate(&mut connection).map_err(|error| error.to_string())?;
            Ok(connection)
        });
        match connection {
            Ok(connection) => {
                debug!(path = location, "index opened");
                Ok(Self {
                    location: location.to_owned(),
                    connection: Arc::new(Mutex::new(connection)),
                })
            }
            Err(error) => Err(CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't open the index at {location}: {error}"),
            )
            .with_hint(
                "It can be rebuilt from the sessions' event logs: move it aside and run again.",
            )),
        }
    }

    /// The identifiers of the migrations applied, in the order they were declared.
    pub async fn applied_migrations(&self) -> Result<Vec<String>, CrampetError> {
        self.read("read the index's migrations", |connection| {
            let applied = applied(connection)?;
            Ok(schema::MIGRATIONS
                .iter()
                .map(|(identifier, _)| (*identifier).to_owned())
                .filter(|identifier| applied.contains(identifier))
                .collect())
        })
        .await
    }

    /// Runs `updates` in one `IMMEDIATE` transaction, committed if it returns `Ok`. Errors from
    /// SQLite become `STORAGE_FAILED` `Couldn't <action>: …`; a `CrampetError` passes through.
    pub async fn write<T: Send + 'static>(
        &self,
        action: impl Into<String>,
        updates: impl FnOnce(&Transaction<'_>) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, CrampetError> {
        self.storing(action.into(), move |connection| {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let value = updates(&transaction)?;
            transaction.commit()?;
            Ok(value)
        })
        .await
    }

    /// Runs `value` on the store; errors as `write`'s.
    pub async fn read<T: Send + 'static>(
        &self,
        action: impl Into<String>,
        value: impl FnOnce(&Connection) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, CrampetError> {
        self.storing(action.into(), move |connection| value(connection))
            .await
    }

    async fn storing<T: Send + 'static>(
        &self,
        action: String,
        operation: impl FnOnce(&mut Connection) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, CrampetError> {
        let connection = Arc::clone(&self.connection);
        // SQLite blocks, up to `BUSY_TIMEOUT` behind another process's write: off the runtime.
        let outcome = tokio::task::spawn_blocking(move || {
            let mut connection = connection.lock().unwrap_or_else(PoisonError::into_inner);
            operation(&mut connection)
        })
        .await;
        match outcome {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(Failure::Crampet(error))) => Err(error),
            Ok(Err(Failure::Sqlite(error))) => Err(CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't {action}: {error}"),
            )),
            Err(join) => Err(CrampetError::new(
                Code::Internal,
                format!("Couldn't {action}: {join}"),
            )),
        }
    }
}

impl fmt::Debug for IndexStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IndexStore({})", self.location)
    }
}

/// GRDB's defaults the Swift build relied on: foreign keys on, and a busy timeout.
fn configure(connection: &Connection) -> rusqlite::Result<()> {
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.busy_timeout(BUSY_TIMEOUT)
}

/// Applies the migrations not applied yet, each in its own transaction, as GRDB's
/// `DatabaseMigrator` does, recording each in `grdb_migrations`.
fn migrate(connection: &mut Connection) -> rusqlite::Result<()> {
    connection.execute_batch(schema::MIGRATIONS_TABLE)?;
    for (identifier, sql) in schema::MIGRATIONS {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let done = transaction
            .query_row(
                "SELECT 1 FROM grdb_migrations WHERE identifier = ?",
                [identifier],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !done {
            transaction.execute_batch(sql)?;
            transaction.execute(
                "INSERT INTO grdb_migrations (identifier) VALUES (?)",
                [identifier],
            )?;
        }
        transaction.commit()?;
    }
    Ok(())
}

fn applied(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = connection.prepare("SELECT identifier FROM grdb_migrations")?;
    let identifiers = statement.query_map([], |row| row.get(0))?;
    identifiers.collect()
}
