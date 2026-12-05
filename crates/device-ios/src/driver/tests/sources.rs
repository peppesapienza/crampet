//! `DriverSourcesTests.swift`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use super::make_driver_products;
use crate::driver::{
    DriverBuild, DriverProducts, DriverSources, SourcesOrigin, XcuiTestDriverLauncher,
};
use crate::test_support::{Temporary, write};

/// `DriverSources::locate` over a temporary folder laid out like each install (D55): a Homebrew
/// prefix, an app bundle, a checkout and a folder named by `CRAMPET_DRIVER_SOURCES`, holding
/// sources or, for the two installs, built products (#138).
struct Layout {
    root: Temporary,
}

impl Layout {
    fn new() -> Self {
        let root = Temporary::folder("crampet-driver-sources");
        // Resolved, as Swift's test resolves the temporary directory.
        let resolved = std::fs::canonicalize(&root.0).unwrap();
        std::mem::forget(root);
        Self {
            root: Temporary(resolved),
        }
    }

    fn prefix(&self) -> PathBuf {
        self.root.0.join("homebrew/Cellar/crampet/0.1.0")
    }
    fn brew_binary(&self) -> PathBuf {
        self.prefix().join("bin/crampet")
    }
    fn brew_sources(&self) -> PathBuf {
        self.prefix().join("share/crampet/driver")
    }
    fn app(&self) -> PathBuf {
        self.root.0.join("Applications/Crampet.app/Contents")
    }
    fn app_binary(&self) -> PathBuf {
        self.app().join("Helpers/crampet")
    }
    fn app_sources(&self) -> PathBuf {
        self.app().join("Resources/driver")
    }
    fn checkout(&self) -> PathBuf {
        self.root.0.join("checkout")
    }
    fn override_folder(&self) -> PathBuf {
        self.root.0.join("override")
    }

    fn locate(
        &self,
        executable: Option<&Path>,
        environment: &[(&str, &str)],
    ) -> Result<DriverSources, CrampetError> {
        let environment: HashMap<String, String> = environment
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        DriverSources::locate(executable, &environment, &self.checkout())
    }
}

fn make_sources(folder: &Path) {
    for path in [
        DriverBuild::MANIFEST,
        "drivers/ios/CrampetDriver.xcodeproj/project.pbxproj",
    ] {
        write(folder, path, "");
    }
    for source in DriverBuild::SOURCE_FOLDERS
        .iter()
        .filter(|s| s.starts_with("packages/"))
    {
        std::fs::create_dir_all(folder.join(source)).unwrap();
    }
}

fn make_binary(path: &Path) {
    write(
        path.parent().unwrap(),
        &path.file_name().unwrap().to_string_lossy(),
        "",
    );
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_environment_variable_wins_over_everything() {
    let layout = Layout::new();
    for folder in [
        layout.override_folder(),
        layout.brew_sources(),
        layout.checkout(),
    ] {
        make_sources(&folder);
    }
    make_binary(&layout.brew_binary());
    let found = layout
        .locate(
            Some(&layout.brew_binary()),
            &[("CRAMPET_DRIVER_SOURCES", &text(&layout.override_folder()))],
        )
        .unwrap();
    assert_eq!(found.root, layout.override_folder());
    assert_eq!(found.origin, SourcesOrigin::Environment);
}

/// A quoted or env-file value reaches crampet with its `~` unexpanded.
#[test]
fn the_environment_variable_expands_a_tilde() {
    let layout = Layout::new();
    let missing = format!("crampet-missing-{}", uuid::Uuid::new_v4());
    let error = layout
        .locate(None, &[("CRAMPET_DRIVER_SOURCES", &format!("~/{missing}"))])
        .unwrap_err();
    let home = std::env::home_dir().unwrap();
    assert!(
        error
            .message
            .contains(&format!("is {}/{missing},", home.display())),
        "{}",
        error.message
    );
}

#[test]
fn an_empty_environment_variable_counts_as_unset() {
    let layout = Layout::new();
    make_sources(&layout.checkout());
    let found = layout
        .locate(None, &[("CRAMPET_DRIVER_SOURCES", "")])
        .unwrap();
    assert_eq!(found.origin, SourcesOrigin::Checkout);
}

/// A folder asked for by name never falls through to another.
#[test]
fn an_environment_variable_without_sources_fails() {
    let layout = Layout::new();
    make_sources(&layout.checkout());
    std::fs::create_dir_all(layout.override_folder()).unwrap();
    let error = layout
        .locate(
            None,
            &[("CRAMPET_DRIVER_SOURCES", &text(&layout.override_folder()))],
        )
        .unwrap_err();
    assert_eq!(error.code, Code::ConfigInvalid);
    assert!(error.message.contains(&format!(
        "CRAMPET_DRIVER_SOURCES is {}",
        layout.override_folder().display()
    )));
    let hint = error.hint.unwrap();
    assert!(hint.contains(
        "packages/core/Sources/Driver, packages/core/Sources/HTTP and packages/core/Sources/Primitives"
    ));
    assert!(hint.contains("unset it"));
}

#[test]
fn a_homebrew_prefix_has_them_in_share() {
    let layout = Layout::new();
    for folder in [layout.brew_sources(), layout.checkout()] {
        make_sources(&folder);
    }
    make_binary(&layout.brew_binary());
    let found = layout.locate(Some(&layout.brew_binary()), &[]).unwrap();
    assert_eq!(found.root, layout.brew_sources());
    assert_eq!(found.origin, SourcesOrigin::Share);
}

/// `/opt/homebrew/bin/crampet` is a symlink into the Cellar, where `share/` is.
#[test]
fn the_executables_symlinks_are_resolved() {
    let layout = Layout::new();
    make_sources(&layout.brew_sources());
    make_binary(&layout.brew_binary());
    let link = layout.root.0.join("homebrew/bin/crampet");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("../Cellar/crampet/0.1.0/bin/crampet", &link).unwrap();
    let found = layout.locate(Some(&link), &[]).unwrap();
    assert_eq!(found.root, layout.brew_sources());
    assert_eq!(found.origin, SourcesOrigin::Share);
}

/// The app's `crampet`, run directly or through the "Install command-line tool" symlink.
#[test]
fn the_app_bundle_has_them_in_resources() {
    let layout = Layout::new();
    for folder in [layout.app_sources(), layout.checkout()] {
        make_sources(&folder);
    }
    make_binary(&layout.app_binary());
    let link = layout.root.0.join("usr/local/bin/crampet");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(layout.app_binary(), &link).unwrap();
    for executable in [layout.app_binary(), link] {
        let found = layout.locate(Some(&executable), &[]).unwrap();
        assert_eq!(found.root, layout.app_sources());
        assert_eq!(found.origin, SourcesOrigin::AppResources);
    }
}

/// Built products win over sources in the same folder.
#[test]
fn an_install_has_built_products() {
    for in_the_app in [false, true] {
        let layout = Layout::new();
        let (binary, folder) = if in_the_app {
            (layout.app_binary(), layout.app_sources())
        } else {
            (layout.brew_binary(), layout.brew_sources())
        };
        for folder in [folder.clone(), layout.checkout()] {
            make_sources(&folder);
        }
        make_driver_products(&folder);
        make_binary(&binary);
        let found = layout.locate(Some(&binary), &[]).unwrap();
        let origin = if in_the_app {
            SourcesOrigin::AppResources
        } else {
            SourcesOrigin::Share
        };
        assert_eq!(found.origin, origin);
        assert_eq!(found.root, folder);
        assert_eq!(
            found.products.map(|p| p.xctestrun),
            Some(folder.join("CrampetDriver.xctestrun"))
        );
    }
}

/// An install with only sources still works: the fallback until #145 (D55).
#[test]
fn installed_sources_have_no_products() {
    let layout = Layout::new();
    make_sources(&layout.brew_sources());
    make_binary(&layout.brew_binary());
    assert_eq!(
        layout
            .locate(Some(&layout.brew_binary()), &[])
            .unwrap()
            .products,
        None
    );
}

/// An `.xctestrun` without the bundles it runs can't start a driver.
#[test]
fn products_without_their_bundles_are_skipped() {
    let layout = Layout::new();
    make_sources(&layout.checkout());
    make_driver_products(&layout.brew_sources());
    std::fs::remove_dir_all(layout.brew_sources().join(DriverProducts::RUNNER)).unwrap();
    make_binary(&layout.brew_binary());
    let found = layout.locate(Some(&layout.brew_binary()), &[]).unwrap();
    assert_eq!(found.origin, SourcesOrigin::Checkout);
    assert_eq!(found.products, None);
}

/// Built products are an install's: the override and the checkout always build from sources.
#[test]
fn the_environment_variable_takes_only_sources() {
    let layout = Layout::new();
    make_driver_products(&layout.override_folder());
    let error = layout
        .locate(
            None,
            &[("CRAMPET_DRIVER_SOURCES", &text(&layout.override_folder()))],
        )
        .unwrap_err();
    assert_eq!(error.code, Code::ConfigInvalid);
}

#[test]
fn a_checkout_with_products_only_isnt_one() {
    let layout = Layout::new();
    make_driver_products(&layout.checkout());
    assert!(layout.locate(None, &[]).is_err());
}

#[test]
fn share_comes_before_resources() {
    let layout = Layout::new();
    let bin = layout.root.0.join("both/bin/crampet");
    make_binary(&bin);
    make_sources(&layout.root.0.join("both/share/crampet/driver"));
    make_sources(&layout.root.0.join("both/Resources/driver"));
    assert_eq!(
        layout.locate(Some(&bin), &[]).unwrap().origin,
        SourcesOrigin::Share
    );
}

/// A folder that's there but incomplete isn't accepted: the next candidate is.
#[test]
fn an_incomplete_candidate_is_skipped() {
    let layout = Layout::new();
    make_sources(&layout.checkout());
    make_binary(&layout.brew_binary());
    make_sources(&layout.brew_sources());
    std::fs::remove_dir_all(layout.brew_sources().join("packages/core/Sources/Driver")).unwrap();
    write(&layout.brew_sources(), "packages/core/Sources/Driver", "");
    let found = layout.locate(Some(&layout.brew_binary()), &[]).unwrap();
    assert_eq!(found.origin, SourcesOrigin::Checkout);
    assert_eq!(found.root, layout.checkout());
}

#[test]
fn the_checkout_is_the_last_candidate() {
    let layout = Layout::new();
    make_sources(&layout.checkout());
    make_binary(&layout.brew_binary());
    let found = layout.locate(Some(&layout.brew_binary()), &[]).unwrap();
    assert_eq!(found.origin, SourcesOrigin::Checkout);
}

#[test]
fn no_candidate_fails_with_where_it_looked_and_a_hint() {
    let layout = Layout::new();
    make_binary(&layout.brew_binary());
    let error = layout.locate(Some(&layout.brew_binary()), &[]).unwrap_err();
    assert_eq!(error.code, Code::BuildFailed);
    for looked in [
        layout.brew_sources(),
        layout.prefix().join("Resources/driver"),
        layout.checkout(),
    ] {
        assert!(error.message.contains(&text(&looked)), "{}", error.message);
    }
    assert!(error.hint.unwrap().contains("Set CRAMPET_DRIVER_SOURCES"));
}

#[test]
fn the_launcher_keeps_only_the_override() {
    let launcher = XcuiTestDriverLauncher::new(
        "/cache",
        &HashMap::from([
            ("CRAMPET_DRIVER_SOURCES".to_owned(), "/src".to_owned()),
            ("SECRET_PASSWORD".to_owned(), "hunter2".to_owned()),
        ]),
    );
    assert_eq!(
        launcher.sources_override,
        HashMap::from([("CRAMPET_DRIVER_SOURCES".to_owned(), "/src".to_owned())])
    );
}

/// `cargo test` runs inside this checkout, which has the sources.
#[test]
fn by_default_this_checkout_has_them() {
    let found = DriverSources::locate_current(&HashMap::new()).unwrap();
    assert_eq!(found.origin, SourcesOrigin::Checkout);
    assert_eq!(found.root, DriverSources::compiled_checkout());
    assert_eq!(found.products, None);
}
