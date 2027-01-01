//! A project's checkout on disk, creating its `.crampet` folder and
//! finding it again.

use crate::support;

use std::fs;

use crampet_flows::FlowRepository;
use crampet_persistence::ProjectFolder;
use crampet_primitives::ProjectId;
use crampet_primitives::error::Code;
use crampet_projects::ProjectConfig;
use crampet_projects::config::{Container, IosTarget, Targets};
use support::TemporaryFolder;

fn config() -> ProjectConfig {
    ProjectConfig::new(
        ProjectId::new("0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B"),
        Targets {
            ios: Some(IosTarget::new(
                Container::Project("App.xcodeproj".to_owned()),
                "App",
                "com.example.app",
            )),
        },
    )
    .unwrap()
}

#[tokio::test]
async fn a_created_project_is_found_from_below_it() {
    // Given an empty folder
    let root = TemporaryFolder::new();
    let folder = ProjectFolder::new(root.path());

    // When a project is created
    folder.create(&config()).unwrap();

    // Then its config and empty flows are there
    assert_eq!(folder.config().unwrap(), config());
    assert_eq!(folder.flows().library().await.unwrap().flows, []);

    // And a folder below leads back to it
    let below = root.join("App/Sources");
    fs::create_dir_all(&below).unwrap();
    assert_eq!(ProjectFolder::containing(&below).unwrap(), folder);
}

#[test]
fn a_project_that_is_already_there_is_refused() {
    // Given a project
    let root = TemporaryFolder::new();
    let folder = ProjectFolder::new(root.path());
    folder.create(&config()).unwrap();

    // When created again
    let error = folder.create(&config()).unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::InvalidArguments);
    assert!(
        error.message.ends_with("is already a Crampet project"),
        "{error}"
    );
}

#[test]
fn a_file_cant_become_a_project() {
    // Given a file
    let root = TemporaryFolder::new();
    let file = root.join("file");
    fs::write(&file, b"").unwrap();

    // When a project is created there
    let error = ProjectFolder::new(&file).create(&config()).unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::InvalidArguments);
}

/// Unix only: Windows has no mode bits that keep a folder's owner from writing in it.
#[cfg(unix)]
#[test]
fn the_file_that_couldnt_be_written_is_named() {
    use std::os::unix::fs::PermissionsExt;

    // Given a read-only `.crampet`
    let root = TemporaryFolder::new();
    let crampet = root.join(".crampet");
    fs::create_dir_all(&crampet).unwrap();
    fs::set_permissions(&crampet, fs::Permissions::from_mode(0o500)).unwrap();
    // Root writes anywhere.
    let writable = fs::create_dir(crampet.join("probe")).is_ok();

    // When a project is created
    let result = ProjectFolder::new(root.path()).create(&config());
    fs::set_permissions(&crampet, fs::Permissions::from_mode(0o700)).unwrap();
    if writable {
        return;
    }

    // Then the error names the path
    let error = result.unwrap_err();
    assert_eq!(error.code, Code::Internal);
    assert!(error.message.contains(".crampet/flows"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_linked_root_is_the_folder_it_links_to() {
    // Given a link to a folder
    let folder = TemporaryFolder::new();
    let root = folder.join("app");
    fs::create_dir_all(&root).unwrap();
    let link = folder.join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();

    // When / Then both are the same project folder
    assert_eq!(ProjectFolder::new(&link), ProjectFolder::new(&root));
}

#[cfg(windows)]
#[test]
fn a_linked_root_is_the_folder_it_links_to() {
    // Given a link to a folder
    let folder = TemporaryFolder::new();
    let root = folder.join("app");
    fs::create_dir_all(&root).unwrap();
    let link = folder.join("link");
    // Creating a directory link needs Developer Mode or an elevated shell.
    if std::os::windows::fs::symlink_dir(&root, &link).is_err() {
        return;
    }

    // When / Then both are the same project folder
    assert_eq!(ProjectFolder::new(&link), ProjectFolder::new(&root));
}
