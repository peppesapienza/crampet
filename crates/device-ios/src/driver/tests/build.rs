use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crampet_primitives::MODEL_KEY_VARIABLES;
use crampet_primitives::error::Code;

use crate::driver::DriverBuild;
use crate::files::entry_names;
use crate::test_support::{FakeProcessRunner, Reply, Temporary, argument_after, write};
use crate::toolchain::Xcode;
use crate::toolchain::tests::xcode_27;

/// Each test gets fake driver sources and an empty cache in a temporary directory.
struct Fixture {
    root: Temporary,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            root: Temporary::folder("crampet-driver-build"),
        };
        for (path, contents) in [
            ("drivers/ios/CrampetDriverCore/Package.swift", "// package"),
            ("drivers/ios/CrampetDriver.xcodeproj/project.pbxproj", "{}"),
            (
                "drivers/ios/CrampetDriverHost/CrampetDriverHostApp.swift",
                "// host",
            ),
            (
                "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift",
                "// driver",
            ),
            ("drivers/ios/README.md", "# readme"),
            (
                "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state",
                "ui state",
            ),
            (
                "drivers/ios/CrampetDriverCore/Sources/CrampetDriverCore/API/DriverCommand.swift",
                "// api",
            ),
        ] {
            fixture.write(contents, path);
        }
        fixture
    }

    fn sources(&self) -> PathBuf {
        self.root.0.join("repo")
    }

    fn cache(&self) -> PathBuf {
        self.root.0.join("cache")
    }

    fn write(&self, contents: &str, path: &str) {
        write(&self.sources(), path, contents);
    }

    fn build(&self, runner: FakeProcessRunner) -> DriverBuild {
        DriverBuild::with_runner(self.sources(), runner).with_cache_root(self.cache())
    }
}

/// Pretends to be `xcodebuild build-for-testing`: writes an .xctestrun into -derivedDataPath.
fn fake_xcodebuild(exit_code: i32) -> FakeProcessRunner {
    FakeProcessRunner::replying(move |command| {
        if exit_code != 0 {
            return Reply::failure(exit_code, "error: Build input file cannot be found");
        }
        let products =
            Path::new(&argument_after(command, "-derivedDataPath")).join("Build/Products");
        std::fs::create_dir_all(products.join("Debug-iphonesimulator")).unwrap();
        std::fs::write(
            products.join("CrampetDriver_CrampetDriver_iphonesimulator27.0.xctestrun"),
            "",
        )
        .unwrap();
        Reply::default()
    })
}

/// Everything the driver compiles or pins counts (#157); nothing else does.
#[test]
fn source_hash_tracks_driver_sources_only() {
    // Given driver sources and their hash
    let fixture = Fixture::new();
    let build = fixture.build(FakeProcessRunner::default());
    let original = build.source_hash().unwrap();
    assert_eq!(original.len(), 64);
    assert_eq!(build.source_hash().unwrap(), original, "stable");

    // When / Then what the driver doesn't compile or pin changes nothing
    fixture.write("# edited", "drivers/ios/README.md");
    fixture.write(
        "other",
        "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state",
    );
    for unrelated in [
        "drivers/ios/CrampetDriverCore/Tests/CrampetDriverCoreTests/GeometryTests.swift",
        "drivers/ios/CrampetDriverCore/.build/debug.yaml",
    ] {
        fixture.write("unrelated", unrelated);
    }
    assert_eq!(
        build.source_hash().unwrap(),
        original,
        "docs, user state, the package's tests and its build folder don't count"
    );

    // When / Then every source and pin changes it
    let mut previous = original;
    for (path, contents) in [
        (
            "drivers/ios/CrampetDriverCore/Sources/CrampetDriverCore/API/DriverCommand.swift",
            "// api v2",
        ),
        (
            "drivers/ios/CrampetDriverCore/Package.swift",
            "// package v2",
        ),
        (
            "drivers/ios/CrampetDriverHost/CrampetDriverHostApp.swift",
            "// host v2",
        ),
        (
            "drivers/ios/CrampetDriver.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved",
            "{}",
        ),
    ] {
        fixture.write(contents, path);
        let next = build.source_hash().unwrap();
        assert_ne!(next, previous, "{path} counts");
        previous = next;
    }

    // When / Then the cache key holds the version, the Xcode build and the hash
    fixture.write(
        "// driver v2",
        "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift",
    );
    let latest = build.source_hash().unwrap();
    assert_ne!(latest, previous);
    assert_eq!(
        build.cache_key(&xcode_27()).unwrap(),
        format!("{}/27A266a/{}", crampet_primitives::VERSION, &latest[..16])
    );
}

#[tokio::test]
async fn the_driver_is_built_once_per_xcode_build_then_taken_from_the_cache() {
    // Given an empty cache
    let fixture = Fixture::new();
    let runner = fake_xcodebuild(0);
    let build = fixture.build(runner.clone());
    let xcode = xcode_27();

    // When the driver is built
    let cold = build.build(Some(&xcode)).await.unwrap();

    // Then only its products are cached, built without any model key
    assert!(!cold.was_cached);
    assert_eq!(cold.cache_key, build.cache_key(&xcode).unwrap());
    assert!(
        cold.xctestrun
            .starts_with(fixture.cache().join(&cold.cache_key))
    );
    assert!(cold.xctestrun.exists());

    assert_eq!(runner.commands()[0].withheld_variables, MODEL_KEY_VARIABLES);
    let arguments = &runner.commands()[0].arguments;
    assert_eq!(
        arguments[..3],
        ["xcodebuild", "build-for-testing", "-project"]
    );
    let has = |value: &Path| arguments.contains(&value.to_string_lossy().into_owned());
    assert!(has(&fixture
        .sources()
        .join("drivers/ios/CrampetDriver.xcodeproj")));
    assert!(arguments.contains(&"generic/platform=iOS Simulator".to_owned()));
    assert!(has(&fixture
        .cache()
        .join(crampet_primitives::VERSION)
        .join("SourcePackages")));
    assert!(
        arguments.contains(&"-onlyUsePackageVersionsFromResolvedFile".to_owned()),
        "the hashed pins only"
    );

    let entry = fixture.cache().join(&cold.cache_key);
    assert_eq!(
        entry_names(entry.parent().unwrap()),
        [entry.file_name().unwrap().to_string_lossy()],
        "no staging"
    );
    assert_eq!(entry_names(&entry), ["Products"], "intermediates removed");

    // When it's built again
    let warm = build.build(Some(&xcode)).await.unwrap();

    // Then the cache answers
    assert!(warm.was_cached);
    assert_eq!(warm.xctestrun, cold.xctestrun);
    assert_eq!(runner.commands().len(), 1);

    // When / Then a new Xcode build is a new key
    let new_xcode = Xcode::new(xcode.developer_directory.clone(), "27.1", "27B5");
    assert!(!build.build(Some(&new_xcode)).await.unwrap().was_cached);
}

/// The app and the CLI of one version share a build; another version builds its own (D55).
#[tokio::test]
async fn a_new_crampet_version_is_a_new_key() {
    // Given this version and another over one cache
    let fixture = Fixture::new();
    let runner = fake_xcodebuild(0);
    let xcode = xcode_27();
    let current = fixture.build(runner.clone());
    let next = fixture.build(runner.clone()).with_crampet_version("9.9.9");

    // When / Then each has a key under its version
    assert!(
        current
            .cache_key(&xcode)
            .unwrap()
            .starts_with(&format!("{}/", crampet_primitives::VERSION))
    );
    assert!(
        next.cache_key(&xcode)
            .unwrap()
            .starts_with("9.9.9/27A266a/")
    );

    // When / Then each builds once
    assert!(!current.build(Some(&xcode)).await.unwrap().was_cached);
    assert!(!next.build(Some(&xcode)).await.unwrap().was_cached);
    assert!(current.build(Some(&xcode)).await.unwrap().was_cached);
    assert_eq!(runner.commands().len(), 2);
    assert_eq!(
        entry_names(&fixture.cache())
            .into_iter()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([crampet_primitives::VERSION.to_owned(), "9.9.9".to_owned()])
    );
}

#[tokio::test]
async fn a_failed_driver_build_is_build_failed_with_the_log() {
    // Given an Xcode that fails
    let fixture = Fixture::new();
    let build = fixture.build(fake_xcodebuild(65));
    let xcode = xcode_27();

    // When the driver is built
    let error = build.build(Some(&xcode)).await.unwrap_err();

    // Then the error quotes the log and points at it
    assert_eq!(error.code, Code::BuildFailed);
    assert!(error.message.contains("Build input file cannot be found"));
    let log = error.hint.unwrap().replace("Full log: ", "");
    assert!(log.ends_with(&format!("{}.failed.log", build.cache_key(&xcode).unwrap())));
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("cannot be found")
    );
}

#[test]
fn missing_sources_are_build_failed() {
    // Given a folder that isn't there
    let fixture = Fixture::new();
    let build = DriverBuild::new("/nonexistent").with_cache_root(fixture.cache());

    // When it's hashed
    let error = build.source_hash().unwrap_err();

    // Then the build fails
    assert_eq!(error.code, Code::BuildFailed);
}
