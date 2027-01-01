use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crampet_primitives::error::Code;
use crampet_primitives::{MODEL_KEY_VARIABLES, ProjectId};
use crampet_processes::ProcessCommand;
use crampet_projects::config::{Container, IosTarget};
use crampet_projects::{AppTarget, BuildStrategy};

use super::{Checkout, XcodeBuildStrategy, canonical_path_for_tests, fingerprint};
use crate::files::{entry_names, modification_date, with_exclusive_lock};
use crate::test_support::{FakeProcessRunner, Reply, Temporary, argument_after};

fn set_modified(path: &Path, date: SystemTime) {
    std::fs::File::open(path)
        .unwrap()
        .set_modified(date)
        .unwrap();
}

fn days_ago(days: f64) -> SystemTime {
    SystemTime::now() - Duration::from_secs_f64(days * 24.0 * 3600.0)
}

// Pruning

/// Pruning against folders in a temporary directory, no Xcode.
struct Pruning {
    folder: Temporary,
}

impl Pruning {
    fn new() -> Self {
        Self {
            folder: Temporary::folder("crampet-pruning"),
        }
    }

    fn builds(&self) -> PathBuf {
        self.folder.0.join("builds")
    }

    /// A checkout of a project, as a build leaves it: `DerivedData`, lock, root record and log.
    /// Its root exists unless `root_exists` is false.
    fn checkout(&self, name: &str, root_exists: bool, built_days_ago: f64) -> Checkout {
        let root = self.folder.0.join("roots").join(name);
        if root_exists {
            std::fs::create_dir_all(&root).unwrap();
        }
        let checkout = Checkout::new(&root, &self.builds());
        std::fs::create_dir_all(checkout.derived_data().join("Build")).unwrap();
        std::fs::write(checkout.derived_data().join("Build/app"), "app").unwrap();
        std::fs::write(checkout.lock(), "").unwrap();
        std::fs::write(checkout.failed_log(), "error").unwrap();
        std::fs::create_dir_all(checkout.apps().join("copy/App.app")).unwrap();
        checkout.record_build();
        Self::age(&checkout, built_days_ago);
        checkout
    }

    fn age(checkout: &Checkout, days: f64) {
        for path in [checkout.root_record(), checkout.lock()] {
            if path.exists() {
                set_modified(&path, days_ago(days));
            }
        }
    }

    fn is_there(checkout: &Checkout) -> bool {
        [
            checkout.derived_data(),
            checkout.apps(),
            checkout.lock(),
            checkout.root_record(),
            checkout.failed_log(),
        ]
        .iter()
        .any(|path| path.exists())
    }

    async fn prune(current: &Checkout) {
        current.prune_others(XcodeBuildStrategy::PRUNE_AFTER).await;
    }
}

/// Another checkout than the one just built: how long ago it was built, and what's left of it.
struct Other {
    name: &'static str,
    root_exists: bool,
    built_days_ago: f64,
    remove: fn(&Checkout) -> Vec<PathBuf>,
    kept: bool,
}

#[tokio::test]
async fn pruning_removes_other_checkouts_whose_root_is_gone_or_that_are_too_old() {
    let nothing = |_: &Checkout| Vec::new();
    let record = |checkout: &Checkout| vec![checkout.root_record()];
    let record_and_lock = |checkout: &Checkout| vec![checkout.root_record(), checkout.lock()];
    let derived_data = |checkout: &Checkout| vec![checkout.derived_data()];
    let other = |name, root_exists, built_days_ago, remove, kept| Other {
        name,
        root_exists,
        built_days_ago,
        remove,
        kept,
    };

    // Given another checkout in each state
    for case in [
        other("root gone", false, 0.0, nothing, false),
        other("built 29 days ago", true, 29.0, nothing, true),
        other("built 31 days ago", true, 31.0, nothing, false),
        other("old, dated by its lock", true, 31.0, record, false),
        other("young, dated by its lock", true, 1.0, record, true),
        // The lock pruning takes isn't a build.
        other("no record or lock", true, 40.0, record_and_lock, false),
        other("DerivedData already gone", false, 0.0, derived_data, false),
    ] {
        let pruning = Pruning::new();
        // The one just built stays, however gone and old it looks.
        let current = pruning.checkout("main", false, 90.0);
        let checkout = pruning.checkout("other", case.root_exists, case.built_days_ago);
        for path in (case.remove)(&checkout) {
            if path.is_dir() {
                std::fs::remove_dir_all(path).unwrap();
            } else {
                std::fs::remove_file(path).unwrap();
            }
        }

        // When the others are pruned
        Pruning::prune(&current).await;

        // Then all of it goes or stays, and the current one stays
        assert_eq!(Pruning::is_there(&checkout), case.kept, "{}", case.name);
        assert!(Pruning::is_there(&current), "{}", case.name);
    }
}

#[tokio::test]
async fn pruning_leaves_a_checkout_that_is_being_built() {
    // Given a checkout with its root gone, and one just built
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let building = pruning.checkout("building", false, 0.0);

    // When / Then it stays while its lock is held
    with_exclusive_lock(&building.lock(), || async {
        Pruning::prune(&current).await;
        assert!(Pruning::is_there(&building));
        Ok(())
    })
    .await
    .unwrap();

    // When / Then it goes once the lock is free
    Pruning::prune(&current).await;
    assert!(!Pruning::is_there(&building));
}

#[tokio::test]
async fn pruning_removes_what_a_gone_checkout_discarded_and_leaves_the_current_ones() {
    // Given both with DerivedData set aside
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let gone = pruning.checkout("gone", false, 0.0);
    for checkout in [&current, &gone] {
        std::fs::create_dir_all(checkout.derived_data()).unwrap();
        checkout.discard_derived_data();
    }
    let discarded = |checkout: &Checkout| {
        entry_names(&checkout.folder)
            .into_iter()
            .filter(|name| name.starts_with(&checkout.discarded_prefix()))
            .count()
    };
    assert_eq!(discarded(&current), 1);
    assert_eq!(discarded(&gone), 1);

    // When the others are pruned
    Pruning::prune(&current).await;

    // Then only the gone one's is removed
    assert_eq!(discarded(&gone), 0);
    assert_eq!(
        discarded(&current),
        1,
        "the current one's is its own build's to delete"
    );
}

#[tokio::test]
async fn pruning_leaves_files_that_are_not_a_checkouts() {
    // Given files named almost like a checkout's
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let builds = pruning.builds();
    let others = [
        "notes.txt",
        "0123456789abcdef.txt",
        "xyz.lock",
        "0123456789abcde.lock",
    ];
    for other in others {
        std::fs::write(builds.join(other), "").unwrap();
    }
    std::fs::create_dir_all(builds.join("Caches")).unwrap();

    // When the others are pruned
    Pruning::prune(&current).await;

    // Then they all stay
    for other in others.iter().chain(&["Caches"]) {
        assert!(builds.join(other).exists(), "{other}");
    }
}

#[test]
fn a_build_records_its_root_and_refreshes_when_it_was_built() {
    // Given a checkout built ten days ago
    let pruning = Pruning::new();
    let root = pruning.folder.0.join("roots/main");
    let current = pruning.checkout("main", true, 10.0);
    let before = modification_date(&current.root_record()).unwrap();

    // When it's built again
    current.record_build();

    // Then the record holds the root, dated now
    let recorded = std::fs::read_to_string(current.root_record()).unwrap();
    assert_eq!(
        recorded,
        canonical_path_for_tests(&root),
        "resolved, with no trailing slash"
    );
    assert!(!recorded.ends_with('/'));
    let after = modification_date(&current.root_record()).unwrap();
    assert!(after.duration_since(before).unwrap() > Duration::from_hours(9 * 24));
}

// XcodeBuildStrategy

/// Each test gets a project folder and an empty builds folder in a temporary directory.
struct Strategy {
    folder: Temporary,
}

fn target() -> AppTarget {
    AppTarget::Ios(IosTarget::new(
        Container::Project("App.xcodeproj".into()),
        "App",
        "dev.crampet.app",
    ))
}

fn project() -> ProjectId {
    ProjectId::new("test-project")
}

type Before = Arc<dyn Fn(&ProcessCommand) + Send + Sync>;

impl Strategy {
    fn new() -> Self {
        let strategy = Self {
            folder: Temporary::folder("crampet-app-build"),
        };
        std::fs::create_dir_all(strategy.root()).unwrap();
        strategy
    }

    fn root(&self) -> PathBuf {
        self.folder.0.join("app")
    }

    fn builds(&self) -> PathBuf {
        self.folder.0.join("builds")
    }

    fn strategy(&self, runner: &FakeProcessRunner) -> XcodeBuildStrategy {
        XcodeBuildStrategy::new(self.builds(), runner.clone())
    }

    async fn build(
        &self,
        runner: &FakeProcessRunner,
        root: &Path,
        force: bool,
    ) -> Result<crampet_projects::Build, crampet_primitives::CrampetError> {
        self.strategy(runner)
            .build(&target(), &project(), root, force)
            .await
    }
}

/// Pretends to be `xcodebuild build`: writes an app with `bundle_id` and `code` into
/// `CONFIGURATION_BUILD_DIR`, after `before` sees the command.
fn fake_xcodebuild(
    bundle_id: &str,
    code: Arc<dyn Fn() -> String + Send + Sync>,
    before: Before,
) -> FakeProcessRunner {
    let bundle_id = bundle_id.to_owned();
    FakeProcessRunner::replying(move |command| {
        before(command);
        let products = command
            .arguments
            .iter()
            .find_map(|a| a.strip_prefix("CONFIGURATION_BUILD_DIR="))
            .expect("CONFIGURATION_BUILD_DIR");
        let app = Path::new(products).join("App.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \
                 \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist \
                 version=\"1.0\">\n<dict>\n\t<key>CFBundleIdentifier</key>\n\t<string>{bundle_id}</string>\n</dict>\n</plist>\n"
            ),
        )
        .unwrap();
        std::fs::write(app.join("App.debug.dylib"), code()).unwrap();
        Reply::default()
    })
}

fn default_xcodebuild() -> FakeProcessRunner {
    fake_xcodebuild(
        "dev.crampet.app",
        Arc::new(|| "code".into()),
        Arc::new(|_| {}),
    )
}

#[tokio::test]
async fn a_build_goes_into_the_checkouts_derived_data_and_hands_out_a_copy() {
    // Given a project
    let test = Strategy::new();
    let runner = default_xcodebuild();

    // When it's built
    let build = test.build(&runner, &test.root(), false).await.unwrap();

    // Then xcodebuild builds for the simulator, without any model provider's key
    let command = &runner.commands()[0];
    assert_eq!(command.withheld_variables, MODEL_KEY_VARIABLES);
    let derived_data = argument_after(command, "-derivedDataPath");
    assert!(
        derived_data.starts_with(
            &test
                .builds()
                .join("test-project")
                .to_string_lossy()
                .into_owned()
        )
    );
    let mut expected: Vec<String> = [
        "xcodebuild",
        "build",
        "-quiet",
        "-project",
        &test.root().join("App.xcodeproj").to_string_lossy(),
        "-scheme",
        "App",
        "-configuration",
        "Debug",
        "-destination",
        "generic/platform=iOS Simulator",
        "-derivedDataPath",
        &derived_data,
        "-skipMacroValidation",
        "-skipPackagePluginValidation",
    ]
    .iter()
    .map(|&s| s.to_owned())
    .collect();
    expected.push(format!("ARCHS={}", XcodeBuildStrategy::host_architecture()));
    expected.push("CODE_SIGNING_ALLOWED=NO".into());
    expected.push(format!(
        "CONFIGURATION_BUILD_DIR={derived_data}Build/Products/Debug-iphonesimulator/"
    ));
    assert_eq!(command.arguments, expected);
    assert!(
        derived_data.ends_with('/'),
        "a folder, as Foundation spells it"
    );
    // Then the app is a fingerprinted copy
    assert_eq!(build.target, target());
    assert_eq!(build.artifact.file_name().unwrap(), "App.app");
    assert!(
        !build.artifact.starts_with(&derived_data),
        "a copy, out of the DerivedData the next build rewrites"
    );
    assert!(build.artifact.exists());
    assert_eq!(build.fingerprint.len(), 16);
    assert!(build.fingerprint.chars().all(|c| c.is_ascii_hexdigit()));
}

#[tokio::test]
async fn the_fingerprint_follows_the_built_apps_code() {
    // Given an app whose code can change
    let test = Strategy::new();
    let code = Arc::new(Mutex::new("v1".to_owned()));
    let runner = fake_xcodebuild(
        "dev.crampet.app",
        Arc::new({
            let code = code.clone();
            move || code.lock().unwrap().clone()
        }),
        Arc::new(|_| {}),
    );

    // When it's built twice unchanged
    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let again = test.build(&runner, &test.root(), false).await.unwrap();

    // Then the fingerprint is the same, and Xcode was asked both times
    assert_eq!(
        again.fingerprint, first.fingerprint,
        "the same app is the same fingerprint"
    );
    assert_eq!(
        runner.commands().len(),
        2,
        "Xcode decides what's up to date"
    );

    // When the code changes
    "v2".clone_into(&mut code.lock().unwrap());
    let changed = test.build(&runner, &test.root(), false).await.unwrap();

    // Then so does the fingerprint
    assert_ne!(
        changed.fingerprint, first.fingerprint,
        "the debug dylib's code counts"
    );
}

#[tokio::test]
async fn each_checkout_has_its_own_derived_data() {
    // Given a project and a worktree of it
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let other = test.folder.0.join("worktree");
    std::fs::create_dir_all(&other).unwrap();

    // When both are built
    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let second = test.build(&runner, &other, false).await.unwrap();

    // Then each has its own app, of the same fingerprint
    assert_ne!(first.artifact, second.artifact);
    assert_eq!(
        first.fingerprint, second.fingerprint,
        "the same app, built twice"
    );
}

#[tokio::test]
async fn only_a_forced_build_starts_from_clean() {
    // Given a build with something left in its DerivedData
    let test = Strategy::new();
    let runner = default_xcodebuild();
    test.build(&runner, &test.root(), false).await.unwrap();
    let derived_data = PathBuf::from(argument_after(&runner.commands()[0], "-derivedDataPath"));
    let marker = derived_data.join("Build/leftover");
    std::fs::write(&marker, "").unwrap();

    // When / Then an incremental build keeps it
    test.build(&runner, &test.root(), false).await.unwrap();
    assert!(marker.exists(), "incremental keeps the output");

    // When / Then a forced one deletes the old DerivedData
    test.build(&runner, &test.root(), true).await.unwrap();
    assert!(!marker.exists(), "force starts from clean");
    let folder = derived_data.parent().unwrap();
    assert!(
        entry_names(folder)
            .iter()
            .all(|name| !name.contains(Checkout::DISCARDED_INFIX)),
        "the old DerivedData is deleted"
    );
}

#[tokio::test]
async fn a_build_deletes_derived_data_a_crash_left_aside() {
    // Given DerivedData set aside and never deleted
    let test = Strategy::new();
    let runner = default_xcodebuild();
    test.build(&runner, &test.root(), false).await.unwrap();
    let derived_data = PathBuf::from(argument_after(&runner.commands()[0], "-derivedDataPath"));
    let name = derived_data
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let leftover = derived_data
        .parent()
        .unwrap()
        .join(format!("{name}{}crashed/Build", Checkout::DISCARDED_INFIX));
    std::fs::create_dir_all(&leftover).unwrap();

    // When the checkout is built
    test.build(&runner, &test.root(), false).await.unwrap();

    // Then it's gone
    assert!(!leftover.parent().unwrap().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn builds_of_one_checkout_take_turns() {
    // Given an Xcode that counts how many builds run at once
    let test = Strategy::new();
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let runner = fake_xcodebuild(
        "dev.crampet.app",
        Arc::new(|| "code".into()),
        Arc::new({
            let (running, most) = (running.clone(), most.clone());
            move |_| {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                running.fetch_sub(1, Ordering::SeqCst);
            }
        }),
    );
    let strategy = test.strategy(&runner);

    // When two are started together
    let builds: Vec<_> = (0..2)
        .map(|_| {
            let (strategy, root) = (strategy.clone(), test.root());
            tokio::spawn(async move { strategy.build(&target(), &project(), &root, false).await })
        })
        .collect();
    for build in builds {
        build.await.unwrap().unwrap();
    }

    // Then both ran, one at a time
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert_eq!(runner.commands().len(), 2);
}

#[tokio::test]
async fn a_build_prunes_checkouts_whose_root_is_gone() {
    // Given a built project and a built worktree
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let worktree = test.folder.0.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let removed = test.build(&runner, &worktree, false).await.unwrap();
    let kept = test.build(&runner, &test.root(), false).await.unwrap();
    assert!(removed.artifact.exists());

    // When the worktree is removed and the project built again
    std::fs::remove_dir_all(&worktree).unwrap();
    let again = test.build(&runner, &test.root(), false).await.unwrap();

    // Then only the project's checkout is left
    assert!(!removed.artifact.exists());
    assert!(
        kept.artifact.exists(),
        "a build's copy stays for the caller"
    );
    assert!(again.artifact.exists());
    let mut left = entry_names(&test.builds().join("test-project"));
    left.sort();
    assert_eq!(
        left.len(),
        4,
        "the DerivedData, lock, root record and copies of the one checkout: {left:?}"
    );
}

#[tokio::test]
async fn a_failed_build_prunes_too() {
    // Given a built worktree that's since been removed
    let test = Strategy::new();
    let worktree = test.folder.0.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let removed = test
        .build(&default_xcodebuild(), &worktree, false)
        .await
        .unwrap();
    std::fs::remove_dir_all(&worktree).unwrap();

    // When a build fails
    let failing = FakeProcessRunner::replying(|_| Reply::failure(65, "error"));
    assert!(test.build(&failing, &test.root(), false).await.is_err());

    // Then the worktree's app is gone all the same
    assert!(
        !removed.artifact.exists(),
        "pruning doesn't depend on how this build went"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pruning_runs_while_xcode_builds() {
    // Given a removed worktree, and an Xcode that watches its app while it builds
    let test = Strategy::new();
    let worktree = test.folder.0.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let removed = test
        .build(&default_xcodebuild(), &worktree, false)
        .await
        .unwrap();
    std::fs::remove_dir_all(&worktree).unwrap();

    let artifact = removed.artifact.clone();
    let seen = Arc::new(Mutex::new(true));
    let runner = fake_xcodebuild(
        "dev.crampet.app",
        Arc::new(|| "code".into()),
        Arc::new({
            let seen = seen.clone();
            move |_| {
                // Pruning started with the build and is quick here, so wait for it to finish.
                for _ in 0..100 {
                    if !artifact.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                *seen.lock().unwrap() = artifact.exists();
            }
        }),
    );

    // When the project is built
    test.build(&runner, &test.root(), false).await.unwrap();

    // Then the app was gone before Xcode finished
    assert!(!*seen.lock().unwrap());
}

#[tokio::test]
async fn the_app_outlives_the_next_build() {
    // Given a project
    let test = Strategy::new();
    let runner = default_xcodebuild();

    // When it's built, then built from clean
    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let second = test.build(&runner, &test.root(), true).await.unwrap();

    // Then the first copy is still whole
    assert_ne!(
        first.artifact, second.artifact,
        "each build has a folder of its own"
    );
    assert!(
        first.artifact.exists(),
        "force deleted the DerivedData it came from"
    );
    assert_eq!(fingerprint(&first.artifact).unwrap(), first.fingerprint);
    assert!(second.artifact.exists());
}

#[tokio::test]
async fn a_build_sweeps_copies_of_the_app_older_than_a_day() {
    // Given two copies, one 25 hours old
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let old = test.build(&runner, &test.root(), false).await.unwrap();
    let recent = test.build(&runner, &test.root(), false).await.unwrap();
    let old_folder = old.artifact.parent().unwrap().to_path_buf();
    set_modified(&old_folder, SystemTime::now() - Duration::from_hours(25));

    // When the project is built again
    let latest = test.build(&runner, &test.root(), false).await.unwrap();

    // Then only the old one is swept
    assert!(!old_folder.exists());
    assert!(recent.artifact.exists());
    assert!(latest.artifact.exists());
}

#[test]
fn one_root_is_one_checkout_however_it_is_spelled() {
    // Given one folder spelled six ways
    let test = Strategy::new();
    let root = test.root();
    let bare = root.to_string_lossy().into_owned();
    let spellings = [
        root,
        PathBuf::from(format!("{bare}/")),
        PathBuf::from(format!("{bare}/.")),
        PathBuf::from(format!("{bare}//")),
        test.folder.0.join("app/../app"),
        PathBuf::from(format!("/private{bare}")),
    ];

    // When each is made a checkout
    let mut names: Vec<String> = spellings
        .iter()
        .map(|spelling| Checkout::new(spelling, &test.builds()).name)
        .collect();
    names.dedup();

    // Then they're one
    assert_eq!(names.len(), 1, "{names:?}");
}

#[tokio::test]
async fn the_app_of_a_configuration_with_a_space_is_found() {
    // Given a target in "Staging Release"
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let ios = IosTarget::new(
        Container::Project("App.xcodeproj".into()),
        "App",
        "dev.crampet.app",
    )
    .with_configuration("Staging Release");

    // When it's built
    let build = test
        .strategy(&runner)
        .build(&AppTarget::Ios(ios), &project(), &test.root(), false)
        .await
        .unwrap();

    // Then the app is found in the folder Xcode was told to use
    assert!(runner.commands()[0].arguments.iter().any(|a| {
        a.starts_with("CONFIGURATION_BUILD_DIR=")
            && a.ends_with("/Build/Products/Staging Release-iphonesimulator/")
    }));
    assert!(build.artifact.exists());
}

#[test]
fn an_unreadable_app_is_build_failed() {
    use std::os::unix::fs::PermissionsExt;

    // Given an app with a file that can't be read
    let test = Strategy::new();
    let app = test.folder.0.join("Broken.app");
    let secret = app.join("locked");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(&secret, "x").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o0)).unwrap();

    // When it's fingerprinted
    let error = fingerprint(&app).unwrap_err();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();

    // Then the error names the file
    assert_eq!(error.code, Code::BuildFailed);
    assert!(error.message.contains("locked"));
}

#[tokio::test]
async fn a_failed_build_keeps_its_log_until_one_succeeds() {
    // Given an Xcode that fails to compile
    let test = Strategy::new();
    let failing =
        FakeProcessRunner::replying(|_| Reply::failure(65, "error: cannot find 'Sesion' in scope"));

    // When the project is built
    let error = test.build(&failing, &test.root(), false).await.unwrap_err();

    // Then the error points at the log
    assert_eq!(error.code, Code::BuildFailed);
    assert!(error.message.contains("scheme `App`"));
    let log = PathBuf::from(error.hint.unwrap().replace("Full log: ", ""));
    assert!(std::fs::read_to_string(&log).unwrap().contains("'Sesion'"));

    // When a later build succeeds
    test.build(&default_xcodebuild(), &test.root(), false)
        .await
        .unwrap();

    // Then the log is gone
    assert!(!log.exists());
}

#[tokio::test]
async fn building_without_xcode_is_toolchain_missing() {
    // Given no `xcodebuild`
    let test = Strategy::new();
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(72, "xcrun: error: unable to find utility \"xcodebuild\"")
    });

    // When the project is built
    let error = test.build(&runner, &test.root(), false).await.unwrap_err();

    // Then it says the toolchain is missing
    assert_eq!(error.code, Code::ToolchainMissing);
}

#[tokio::test]
async fn an_app_with_another_bundle_id_is_build_failed() {
    // Given a scheme that builds another app
    let test = Strategy::new();
    let runner = fake_xcodebuild(
        "dev.crampet.other",
        Arc::new(|| "code".into()),
        Arc::new(|_| {}),
    );

    // When the project is built
    let error = test.build(&runner, &test.root(), false).await.unwrap_err();

    // Then the error names what was built, and the setting to fix
    assert_eq!(error.code, Code::BuildFailed);
    assert!(
        error.message.contains("`App.app` (dev.crampet.other)"),
        "{}",
        error.message
    );
    assert!(error.hint.unwrap().contains("bundleId"));
}
