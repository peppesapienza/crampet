//! The projects this machine knows.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, ProjectId};
use crampet_projects::{KnownProject, ProjectRepository};

use super::IndexStore;
use super::records::Seconds;

/// The projects this machine knows, in the index (`crampet.sqlite`).
#[derive(Debug, Clone)]
pub struct SqliteProjectRepository {
    store: IndexStore,
}

impl SqliteProjectRepository {
    pub fn new(store: IndexStore) -> Self {
        Self { store }
    }
}

#[async_trait]
impl ProjectRepository for SqliteProjectRepository {
    async fn record(
        &self,
        project: &ProjectId,
        root: &Path,
        at: SystemTime,
    ) -> Result<(), CrampetError> {
        let (id, root) = (project.as_str().to_owned(), root.display().to_string());
        self.store
            .write(format!("record project {project}"), move |transaction| {
                transaction.execute(
                    "INSERT INTO projects (id, root, seen_at) VALUES (?1, ?2, ?3) \
                     ON CONFLICT (id) DO UPDATE SET root = ?2, seen_at = ?3",
                    (id, root, Seconds::from(at)),
                )?;
                Ok(())
            })
            .await
    }

    async fn projects(&self) -> Result<Vec<KnownProject>, CrampetError> {
        self.store
            .read("read the known projects", |connection| {
                let mut statement = connection
                    .prepare("SELECT id, root, seen_at FROM projects ORDER BY seen_at DESC")?;
                let rows = statement.query_map([], |row| {
                    Ok(KnownProject {
                        id: ProjectId::new(row.get::<_, String>(0)?),
                        root: PathBuf::from(row.get::<_, String>(1)?),
                        seen_at: row.get::<_, Seconds>(2)?.into(),
                    })
                })?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .await
    }
}
