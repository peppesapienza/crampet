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
        // Resolved, as `locate` resolves the executable's symlinks.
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
    for source in DriverBuild::SOURCE_FOLDERS {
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

fn link(target: impl AsRef<Path>, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, at).unwrap();
}

/// Lays the layout out; the executable that runs and `CRAMPET_DRIVER_SOURCES`, if set.
type Arrange = fn(&Layout) -> (Option<PathBuf>, Option<String>);

/// A case's name, layout, and the root and origin expected.
type Case = (&'static str, Arrange, fn(&Layout) -> PathBuf, SourcesOrigin);

#[test]
#[expect(clippy::too_many_lines, reason = "one table of layouts")]
fn the_first_candidate_with_sources_is_taken() {
    let cases: [Case; 9] = [
        (
            "the environment variable wins over everything",
            |layout| {
                make_sources(&layout.override_folder());
                make_sources(&layout.brew_sources());
                make_sources(&layout.checkout());
                make_binary(&layout.brew_binary());
                let variable = text(&layout.override_folder());
                (Some(layout.brew_binary()), Some(variable))
            },
            Layout::override_folder,
            SourcesOrigin::Environment,
        ),
        (
            "an empty environment variable counts as unset",
            |layout| {
                make_sources(&layout.checkout());
                (None, Some(String::new()))
            },
            Layout::checkout,
            SourcesOrigin::Checkout,
        ),
        (
            "a Homebrew prefix has them in share, through its symlink",
            |layout| {
                // `/opt/homebrew/bin/crampet` is a symlink into the Cellar, where `share/` is.
                make_sources(&layout.brew_sources());
                make_sources(&layout.checkout());
                make_binary(&layout.brew_binary());
                let bin = layout.root.0.join("homebrew/bin/crampet");
                link("../Cellar/crampet/0.1.0/bin/crampet", &bin);
                (Some(bin), None)
            },
            Layout::brew_sources,
            SourcesOrigin::Share,
        ),
        (
            "the app bundle has them in resources",
            |layout| {
                make_sources(&layout.app_sources());
                make_sources(&layout.checkout());
                make_binary(&layout.app_binary());
                (Some(layout.app_binary()), None)
            },
            Layout::app_sources,
            SourcesOrigin::AppResources,
        ),
        (
            "so does its installed command-line tool",
            |layout| {
                make_sources(&layout.app_sources());
                make_binary(&layout.app_binary());
                let bin = layout.root.0.join("usr/local/bin/crampet");
                link(layout.app_binary(), &bin);
                (Some(bin), None)
            },
            Layout::app_sources,
            SourcesOrigin::AppResources,
        ),
        (
            "share comes before resources",
            |layout| {
                let bin = layout
                    .root
                    .0
                    .join("homebrew/Cellar/crampet/0.1.0/bin/crampet");
                make_binary(&bin);
                make_sources(&layout.brew_sources());
                make_sources(&layout.prefix().join("Resources/driver"));
                (Some(bin), None)
            },
            Layout::brew_sources,
            SourcesOrigin::Share,
        ),
        (
            "an incomplete candidate is skipped",
            |layout| {
                make_sources(&layout.checkout());
                make_binary(&layout.brew_binary());
                make_sources(&layout.brew_sources());
                let package = "drivers/ios/CrampetDriverCore/Sources";
                std::fs::remove_dir_all(layout.brew_sources().join(package)).unwrap();
                write(&layout.brew_sources(), package, "");
                (Some(layout.brew_binary()), None)
            },
            Layout::checkout,
            SourcesOrigin::Checkout,
        ),
        (
            "products without their bundles are skipped",
            |layout| {
                make_sources(&layout.checkout());
                make_driver_products(&layout.brew_sources());
                let runner = layout.brew_sources().join(DriverProducts::RUNNER);
                std::fs::remove_dir_all(runner).unwrap();
                make_binary(&layout.brew_binary());
                (Some(layout.brew_binary()), None)
            },
            Layout::checkout,
            SourcesOrigin::Checkout,
        ),
        (
            "the checkout is the last candidate",
            |layout| {
                make_sources(&layout.checkout());
                make_binary(&layout.brew_binary());
                (Some(layout.brew_binary()), None)
            },
            Layout::checkout,
            SourcesOrigin::Checkout,
        ),
    ];
    for (name, arrange, root, origin) in cases {
        // Given the layout
        let layout = Layout::new();
        let (executable, variable) = arrange(&layout);
        let environment: Vec<(&str, &str)> = variable
            .iter()
            .map(|value| ("CRAMPET_DRIVER_SOURCES", value.as_str()))
            .collect();

        // When the sources are located
        let found = layout.locate(executable.as_deref(), &environment).unwrap();

        // Then they're the expected ones, and sources have no built products
        assert_eq!(found.root, root(&layout), "{name}");
        assert_eq!(found.origin, origin, "{name}");
        assert_eq!(found.products, None, "{name}");
    }
}

/// Built products win over sources in the same folder (#138).
#[test]
fn an_install_has_built_products() {
    for in_the_app in [false, true] {
        // Given an install holding sources and products, and a checkout
        let layout = Layout::new();
        let (binary, folder, origin) = if in_the_app {
            let sources = layout.app_sources();
            (layout.app_binary(), sources, SourcesOrigin::AppResources)
        } else {
            let sources = layout.brew_sources();
            (layout.brew_binary(), sources, SourcesOrigin::Share)
        };
        make_sources(&folder);
        make_sources(&layout.checkout());
        make_driver_products(&folder);
        make_binary(&binary);

        // When the sources are located
        let found = layout.locate(Some(&binary), &[]).unwrap();

        // Then the install's products are taken
        assert_eq!(found.origin, origin);
        assert_eq!(found.root, folder);
        assert_eq!(
            found.products.map(|p| p.xctestrun),
            Some(folder.join("CrampetDriver.xctestrun"))
        );
    }
}

/// A quoted or env-file value reaches crampet with its `~` unexpanded.
#[test]
fn the_environment_variable_expands_a_tilde() {
    // Given a value under `~` that isn't there
    let layout = Layout::new();
    let missing = format!("crampet-missing-{}", uuid::Uuid::new_v4());
    let value = format!("~/{missing}");

    // When the sources are located
    let error = layout
        .locate(None, &[("CRAMPET_DRIVER_SOURCES", &value)])
        .unwrap_err();

    // Then the error names the folder under home
    let folder = format!("is {}/{missing},", crate::files::home().display());
    assert!(error.message.contains(&folder), "{}", error.message);
}

/// A folder asked for by name never falls through to another, and takes only sources.
#[test]
fn an_environment_variable_without_sources_is_config_invalid() {
    // Given a checkout, and an override that is empty or holds only built products
    for products in [false, true] {
        let layout = Layout::new();
        make_sources(&layout.checkout());
        std::fs::create_dir_all(layout.override_folder()).unwrap();
        if products {
            make_driver_products(&layout.override_folder());
        }

        // When the sources are located
        let value = text(&layout.override_folder());
        let error = layout
            .locate(None, &[("CRAMPET_DRIVER_SOURCES", &value)])
            .unwrap_err();

        // Then the error says what the folder lacks
        assert_eq!(error.code, Code::ConfigInvalid);
        let named = format!("CRAMPET_DRIVER_SOURCES is {value}");
        assert!(error.message.contains(&named), "{}", error.message);
        let hint = error.hint.unwrap();
        assert!(hint.contains(
            "drivers/ios/CrampetDriverUITests and drivers/ios/CrampetDriverCore/Sources"
        ));
        assert!(hint.contains("unset it"));
    }
}

#[test]
fn no_candidate_fails_with_where_it_looked_and_a_hint() {
    // Given a checkout holding only built products, which don't count there
    let layout = Layout::new();
    make_driver_products(&layout.checkout());
    make_binary(&layout.brew_binary());

    // When the sources are located
    let error = layout.locate(Some(&layout.brew_binary()), &[]).unwrap_err();

    // Then the error lists the folders and the way out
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
fn the_launcher_keeps_only_the_override_from_the_environment() {
    // Given an environment holding a secret
    let environment = HashMap::from([
        ("CRAMPET_DRIVER_SOURCES".to_owned(), "/src".to_owned()),
        ("SECRET_PASSWORD".to_owned(), "hunter2".to_owned()),
    ]);

    // When a launcher is made of it
    let launcher = XcuiTestDriverLauncher::new("/cache", &environment);

    // Then only the override is kept
    assert_eq!(
        launcher.sources_override,
        HashMap::from([("CRAMPET_DRIVER_SOURCES".to_owned(), "/src".to_owned())])
    );
}

/// `cargo test` runs inside this checkout, which has the sources.
#[test]
fn by_default_this_checkout_has_them() {
    // Given an empty environment
    let environment = HashMap::new();

    // When the running binary's sources are located
    let found = DriverSources::locate_current(&environment).unwrap();

    // Then they're this checkout's
    assert_eq!(found.origin, SourcesOrigin::Checkout);
    assert_eq!(found.root, DriverSources::compiled_checkout());
    assert_eq!(found.products, None);
}
