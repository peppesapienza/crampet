//! How the index's columns hold the domain's values, as the Swift build's GRDB records wrote
//! them (IndexRecords.swift): dates as seconds since the reference date, durations in whole
//! milliseconds, enums by raw value.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowSnapshotId, RunId};
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crampet_execution::RunStatus;

use super::Failure;

/// Foundation's reference date, 2001-01-01: 978,307,200 s, 11,323 days, after 1970.
const REFERENCE_DATE: Duration = Duration::from_hours(271_752);

/// A date as the index keeps it: seconds since the reference date, a `REAL` that round-trips a
/// Swift `Date` exactly. Converted from the reference date, not 1970, so no bit is lost to an
/// offset added in floating point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Seconds(pub f64);

impl From<SystemTime> for Seconds {
    fn from(date: SystemTime) -> Self {
        let reference = UNIX_EPOCH + REFERENCE_DATE;
        Self(match date.duration_since(reference) {
            Ok(after) => after.as_secs_f64(),
            Err(before) => -before.duration().as_secs_f64(),
        })
    }
}

impl From<Seconds> for SystemTime {
    fn from(seconds: Seconds) -> Self {
        let reference = UNIX_EPOCH + REFERENCE_DATE;
        if seconds.0 >= 0.0 {
            reference + Duration::from_secs_f64(seconds.0)
        } else {
            reference - Duration::from_secs_f64(-seconds.0)
        }
    }
}

impl ToSql for Seconds {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for Seconds {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        f64::column_result(value).map(Self)
    }
}

/// `date` as a date read back from the index: what a `Date` the Swift build stored was.
pub(crate) fn index_precision(date: SystemTime) -> SystemTime {
    Seconds::from(date).into()
}

/// A duration as the index keeps it: whole milliseconds, rounded down.
pub(crate) fn milliseconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

pub(crate) fn from_milliseconds(milliseconds: i64) -> Duration {
    Duration::from_millis(u64::try_from(milliseconds).unwrap_or(0))
}

/// A value stored by its raw value: the string its serde form is.
pub(crate) fn raw(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(raw)) => raw,
        other => panic!("not stored by a raw value: {other:?}"),
    }
}

/// A value read back from its raw value.
pub(crate) fn from_raw<T: DeserializeOwned>(raw: &str) -> Result<T, FromSqlError> {
    serde_json::from_value(serde_json::Value::String(raw.to_owned()))
        .map_err(|error| FromSqlError::Other(Box::new(error)))
}

/// FNV-1a (64-bit) of the UTF-8 bytes: the same in every process and on every machine, so it can
/// be stored. It only narrows the lookup of a flow snapshot; texts are still compared whole, so a
/// collision costs nothing (D23).
pub fn lookup_key(text: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    i64::from_ne_bytes(hash.to_ne_bytes())
}

/// The version of a canonical flow text: its snapshot, stored the first time it's seen (D23).
/// The write transaction is `IMMEDIATE`, so no other writer can store the text in between.
pub(crate) fn snapshot(
    transaction: &Transaction<'_>,
    text: &str,
) -> rusqlite::Result<FlowSnapshotId> {
    let key = lookup_key(text);
    let stored: Option<i64> = transaction
        .query_row(
            "SELECT id FROM flow_snapshots WHERE text_key = ? AND text = ?",
            (key, text),
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = stored {
        return Ok(FlowSnapshotId(id));
    }
    transaction.execute(
        "INSERT INTO flow_snapshots (text_key, text) VALUES (?, ?)",
        (key, text),
    )?;
    Ok(FlowSnapshotId(transaction.last_insert_rowid()))
}

/// Checks that `run` is still running: a finished run is immutable. `INVALID_ARGS` otherwise.
pub(crate) fn running_run(connection: &Connection, run: &RunId) -> Result<(), Failure> {
    let status: Option<String> = connection
        .query_row(
            "SELECT status FROM runs WHERE id = ?",
            [run.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(status) = status else {
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("No run {run} in the index."),
        )
        .into());
    };
    if status != raw(&RunStatus::Running) {
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("Run {run} has finished ({status}); it can't change."),
        )
        .into());
    }
    Ok(())
}

/// An error from its stored columns; `None` without a code.
pub(crate) fn stored_error(
    code: Option<String>,
    message: Option<String>,
    hint: Option<String>,
) -> Result<Option<CrampetError>, Failure> {
    let Some(code) = code else {
        return Ok(None);
    };
    let Some(message) = message else {
        return Err(CrampetError::new(
            Code::StorageFailed,
            format!("A stored {code} error has no message."),
        )
        .with_hint("The index can be rebuilt from the sessions' event logs.")
        .into());
    };
    let code: Code = from_raw(&code).map_err(|error| {
        Failure::Sqlite(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(error),
        ))
    })?;
    Ok(Some(CrampetError {
        code,
        message,
        hint,
    }))
}
