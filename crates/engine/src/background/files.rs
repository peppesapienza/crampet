//! The service's files, in `background/` of the store: its lock, and where it answers.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::folder;
use crate::EngineConfiguration;

/// Where the service answers, and what each side shows the other to prove that it can use this
/// user's files: `token` the command's, `proof` the service's.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Address {
    pub(super) port: u16,
    pub(super) token: String,
    pub(super) proof: String,
}

#[derive(Debug, Clone)]
pub(super) struct Files(PathBuf);

impl Files {
    pub(super) fn new(configuration: &EngineConfiguration) -> Self {
        Self(folder(configuration))
    }

    pub(super) fn log(&self) -> PathBuf {
        self.0.join("service.log")
    }

    fn address_file(&self) -> PathBuf {
        self.0.join("service.json")
    }

    /// The service's, for as long as it runs; `None` when another one still has it after `wait`,
    /// which one that is ending needs to stop its drivers.
    pub(super) async fn lock(&self, wait: Duration) -> Result<Option<File>, CrampetError> {
        self.create()?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.join("service.lock"))
            .map_err(|error| self.failed(error))?;
        let deadline = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(self.failed(error)),
            }
        }
    }

    pub(super) fn create(&self) -> Result<(), CrampetError> {
        fs::create_dir_all(&self.0).map_err(|error| self.failed(error))
    }

    /// Empties the log, for the service that has the lock: the last one's is of no more use.
    pub(super) fn clear_log(&self) {
        if let Ok(log) = OpenOptions::new().write(true).open(self.log()) {
            let _ = log.set_len(0);
        }
    }

    /// Only the user can read it, from before it has the token.
    pub(super) fn publish(&self, address: &Address) -> Result<(), CrampetError> {
        let write = || {
            let temporary = self.0.join("service.json.tmp");
            let _ = fs::remove_file(&temporary);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary)?;
            file.write_all(&serde_json::to_vec(address)?)?;
            drop(file);
            fs::rename(&temporary, self.address_file())
        };
        write().map_err(|error| self.failed(error))
    }

    pub(super) fn withdraw(&self) {
        let _ = fs::remove_file(self.address_file());
    }

    /// `None` when no service has published one. A killed service leaves its own behind.
    pub(super) fn address(&self) -> Option<Address> {
        serde_json::from_slice(&fs::read(self.address_file()).ok()?).ok()
    }

    #[track_caller]
    fn failed(&self, error: io::Error) -> CrampetError {
        CrampetError::new(
            Code::StorageFailed,
            format!("Can't write in {}: {error}", self.0.display()),
        )
        .with_source(error)
    }
}
