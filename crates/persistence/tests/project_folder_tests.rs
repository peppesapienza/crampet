//! ProjectFolderTests.swift: a project's checkout on disk, creating its `.crampet` folder and
//! finding it again.

mod support;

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
async fn creates_the_config_and_flows_and_finds_them_again() {
    let root = TemporaryFolder::new();
    let folder = ProjectFolder::new(root.path());

    folder.create(&config()).unwrap();

    assert_eq!(folder.config().unwrap(), config());
    assert_eq!(folder.flows().library().await.unwrap().flows, []);
    let below = root.join("App/Sources");
    fs::create_dir_all(&below).unwrap();
    assert_eq!(ProjectFolder::containing(&below).unwrap(), folder);
}

#[test]
fn refuses_a_project_that_is_already_there() {
    let root = TemporaryFolder::new();
    let folder = ProjectFolder::new(root.path());
    folder.create(&config()).unwrap();

    let error = folder.create(&config()).unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    assert!(
        error.message.ends_with("is already a Crampet project"),
        "{error}"
    );
}

#[test]
fn refuses_a_folder_that_isnt_one() {
    let root = TemporaryFolder::new();
    let file = root.join("file");
    fs::write(&file, b"").unwrap();

    let error = ProjectFolder::new(&file).create(&config()).unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}

/// Unix only: Windows has no mode bits that keep a folder's owner from writing in it.
#[cfg(unix)]
#[test]
fn names_the_file_that_couldnt_be_written() {
    use std::os::unix::fs::PermissionsExt;

    let root = TemporaryFolder::new();
    let crampet = root.join(".crampet");
    fs::create_dir_all(&crampet).unwrap();
    fs::set_permissions(&crampet, fs::Permissions::from_mode(0o500)).unwrap();
    // Root writes anywhere.
    let writable = fs::create_dir(crampet.join("probe")).is_ok();

    let result = ProjectFolder::new(root.path()).create(&config());
    fs::set_permissions(&crampet, fs::Permissions::from_mode(0o700)).unwrap();

    if writable {
        return;
    }
    let error = result.unwrap_err();
    assert_eq!(error.code, Code::Internal);
    assert!(error.message.contains(".crampet/flows"), "{error}");
}

#[cfg(unix)]
#[test]
fn resolves_links_in_the_root() {
    let folder = TemporaryFolder::new();
    let root = folder.join("app");
    fs::create_dir_all(&root).unwrap();
    let link = folder.join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();

    assert_eq!(ProjectFolder::new(&link), ProjectFolder::new(&root));
}

#[cfg(windows)]
#[test]
fn resolves_links_in_the_root() {
    let folder = TemporaryFolder::new();
    let root = folder.join("app");
    fs::create_dir_all(&root).unwrap();
    let link = folder.join("link");
    // Creating a directory link needs Developer Mode or an elevated shell.
    if std::os::windows::fs::symlink_dir(&root, &link).is_err() {
        return;
    }

    assert_eq!(ProjectFolder::new(&link), ProjectFolder::new(&root));
}
