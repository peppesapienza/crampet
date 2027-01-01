//! The index file, its versioned migrations, applied once, and the
//! projects it knows.

use crate::support;

use std::path::Path;
use std::time::Duration;

use crampet_persistence::{IndexStore, SqliteProjectRepository};
use crampet_primitives::ProjectId;
use crampet_projects::ProjectRepository;
use support::{TemporaryFolder, since_1970};

#[tokio::test]
async fn a_reopened_index_isnt_migrated_again() {
    // Given an index with a project
    let folder = TemporaryFolder::new();
    let path = folder.join("crampet-index/crampet.sqlite");
    let first = IndexStore::open(&path).unwrap();
    SqliteProjectRepository::new(first)
        .record(
            &ProjectId::new("p1"),
            Path::new("/work/app"),
            since_1970(0.0),
        )
        .await
        .unwrap();

    // When opened again
    let second = IndexStore::open(&path).unwrap();

    // Then no migration ran twice, and it has the project
    assert_eq!(second.applied_migrations().await.unwrap(), ["v1", "v2"]);
    let known = SqliteProjectRepository::new(second)
        .projects()
        .await
        .unwrap();
    assert_eq!(
        known.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["p1"]
    );
}

/// Apple's SQLite keeps `-wal` and `-shm` on close, and a read-only
/// reader (`crampet-parity`) needs them, so the Rust store keeps them too.
#[tokio::test]
async fn the_wal_files_stay_for_read_only_readers() {
    // Given an index that was written and closed
    let folder = TemporaryFolder::new();
    let path = folder.join("crampet.sqlite");
    let store = IndexStore::open(&path).unwrap();
    SqliteProjectRepository::new(store)
        .record(
            &ProjectId::new("p1"),
            Path::new("/work/app"),
            since_1970(0.0),
        )
        .await
        .unwrap();

    // When / Then the WAL files stay
    assert!(folder.join("crampet.sqlite-wal").exists());
    assert!(folder.join("crampet.sqlite-shm").exists());

    // And a read-only reader sees the row
    let reader = rusqlite::Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap();
    let projects: i64 = reader
        .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
        .unwrap();
    assert_eq!(projects, 1);
}

#[tokio::test]
async fn a_project_is_listed_where_and_when_it_was_last_seen() {
    // Given an empty index
    let projects = SqliteProjectRepository::new(IndexStore::in_memory().unwrap());
    let start = since_1970(1_791_900_000.0);

    // When two projects are recorded, and one again after moving
    projects
        .record(&ProjectId::new("a"), Path::new("/work/a"), start)
        .await
        .unwrap();
    projects
        .record(
            &ProjectId::new("b"),
            Path::new("/work/b"),
            start + Duration::from_secs(1),
        )
        .await
        .unwrap();
    projects
        .record(
            &ProjectId::new("a"),
            Path::new("/moved/a"),
            start + Duration::from_secs(2),
        )
        .await
        .unwrap();

    // Then the newest is first, at its new root
    let known = projects.projects().await.unwrap();
    assert_eq!(
        known.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(known[0].root, Path::new("/moved/a"));
    assert_eq!(known[0].seen_at, start + Duration::from_secs(2));
}
