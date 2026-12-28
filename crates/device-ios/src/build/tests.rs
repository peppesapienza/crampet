use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crampet_primitives::error::Code;
use crampet_primitives::{MODEL_KEY_VARIABLES, ProjectId};
use crampet_processes::ProcessCommand;
use crampet_projects::config::{Container, IosTarget};
use crampet_projects::{AppTarget, BuildStrategy};

use super::{Architecture, Checkout, XcodeBuildStrategy, canonical_path_for_tests, fingerprint};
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

#[tokio::test]
async fn removes_a_checkout_whose_root_is_gone() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let removed = pruning.checkout("removed-worktree", false, 0.0);

    Pruning::prune(&current).await;
    assert!(
        !Pruning::is_there(&removed),
        "its DerivedData, lock, root record and log"
    );
    assert!(Pruning::is_there(&current));
}

#[tokio::test]
async fn keeps_a_checkout_built_recently_once_its_root_is_there() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let recent = pruning.checkout("recent", true, 29.0);

    Pruning::prune(&current).await;
    assert!(Pruning::is_there(&recent));
}

#[tokio::test]
async fn removes_a_checkout_not_built_for_the_max_age() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let forgotten = pruning.checkout("forgotten", true, 31.0);

    Pruning::prune(&current).await;
    assert!(!Pruning::is_there(&forgotten));
    assert!(Pruning::is_there(&current));
}

#[tokio::test]
async fn never_removes_the_checkout_just_built() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", false, 90.0);

    Pruning::prune(&current).await;
    assert!(Pruning::is_there(&current));
}

#[tokio::test]
async fn age_of_a_folder_without_a_root_record_is_its_locks() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let old = pruning.checkout("old", true, 31.0);
    let young = pruning.checkout("young", true, 1.0);
    for checkout in [&old, &young] {
        std::fs::remove_file(checkout.root_record()).unwrap();
    }

    Pruning::prune(&current).await;
    assert!(!Pruning::is_there(&old));
    assert!(Pruning::is_there(&young));
}

#[tokio::test]
async fn leaves_a_checkout_that_is_being_built() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let building = pruning.checkout("building", false, 0.0);

    with_exclusive_lock(&building.lock(), || async {
        Pruning::prune(&current).await;
        assert!(Pruning::is_there(&building));
        Ok(())
    })
    .await
    .unwrap();

    Pruning::prune(&current).await;
    assert!(!Pruning::is_there(&building));
}

#[tokio::test]
async fn removes_what_a_gone_checkout_discarded_and_leaves_the_current_ones() {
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

    Pruning::prune(&current).await;
    assert_eq!(discarded(&gone), 0);
    assert_eq!(
        discarded(&current),
        1,
        "the current one's is its own build's to delete"
    );
}

#[tokio::test]
async fn leaves_files_that_are_not_a_checkouts() {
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

    Pruning::prune(&current).await;
    for other in others.iter().chain(&["Caches"]) {
        assert!(builds.join(other).exists(), "{other}");
    }
}

#[tokio::test]
async fn prunes_a_leftover_with_neither_root_record_nor_lock_and_does_not_keep_it_by_its_new_lock()
{
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let leftover = pruning.checkout("leftover", true, 40.0);
    for path in [leftover.root_record(), leftover.lock()] {
        std::fs::remove_file(path).unwrap();
    }

    Pruning::prune(&current).await;
    assert!(
        !Pruning::is_there(&leftover),
        "the lock pruning takes isn't a build"
    );
}

#[tokio::test]
async fn prunes_leftovers_whose_derived_data_is_already_gone() {
    let pruning = Pruning::new();
    let current = pruning.checkout("main", true, 0.0);
    let half = pruning.checkout("half", false, 0.0);
    std::fs::remove_dir_all(half.derived_data()).unwrap();

    Pruning::prune(&current).await;
    assert!(!Pruning::is_there(&half));
}

#[test]
fn a_build_records_its_root_and_refreshes_when_it_was_built() {
    let pruning = Pruning::new();
    let root = pruning.folder.0.join("roots/main");
    let current = pruning.checkout("main", true, 10.0);
    let before = modification_date(&current.root_record()).unwrap();

    current.record_build();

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
async fn builds_into_the_checkouts_derived_data() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let build = test.build(&runner, &test.root(), false).await.unwrap();

    let command = &runner.commands()[0];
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
async fn the_apps_build_gets_no_model_providers_key() {
    let test = Strategy::new();
    let runner = default_xcodebuild();

    test.build(&runner, &test.root(), false).await.unwrap();

    for command in runner.commands() {
        assert_eq!(command.withheld_variables, MODEL_KEY_VARIABLES);
    }
}

#[tokio::test]
async fn fingerprint_is_the_built_app() {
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

    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let again = test.build(&runner, &test.root(), false).await.unwrap();
    assert_eq!(
        again.fingerprint, first.fingerprint,
        "the same app is the same fingerprint"
    );
    assert_eq!(
        runner.commands().len(),
        2,
        "Xcode decides what's up to date"
    );

    "v2".clone_into(&mut code.lock().unwrap());
    let changed = test.build(&runner, &test.root(), false).await.unwrap();
    assert_ne!(
        changed.fingerprint, first.fingerprint,
        "the debug dylib's code counts"
    );
}

#[tokio::test]
async fn each_checkout_has_its_own_derived_data() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let other = test.folder.0.join("worktree");
    std::fs::create_dir_all(&other).unwrap();

    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let second = test.build(&runner, &other, false).await.unwrap();
    assert_ne!(first.artifact, second.artifact);
    assert_eq!(
        first.fingerprint, second.fingerprint,
        "the same app, built twice"
    );
}

#[tokio::test]
async fn force_builds_from_clean() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    test.build(&runner, &test.root(), false).await.unwrap();
    let derived_data = PathBuf::from(argument_after(&runner.commands()[0], "-derivedDataPath"));
    let marker = derived_data.join("Build/leftover");
    std::fs::write(&marker, "").unwrap();

    test.build(&runner, &test.root(), false).await.unwrap();
    assert!(marker.exists(), "incremental keeps the output");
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
async fn deletes_derived_data_a_crash_left_aside() {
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

    test.build(&runner, &test.root(), false).await.unwrap();
    assert!(!leftover.parent().unwrap().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn builds_of_one_checkout_take_turns() {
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
                std::thread::sleep(Duration::from_millis(100));
                running.fetch_sub(1, Ordering::SeqCst);
            }
        }),
    );
    let strategy = test.strategy(&runner);
    let builds: Vec<_> = (0..2)
        .map(|_| {
            let (strategy, root) = (strategy.clone(), test.root());
            tokio::spawn(async move { strategy.build(&target(), &project(), &root, false).await })
        })
        .collect();
    for build in builds {
        build.await.unwrap().unwrap();
    }
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert_eq!(runner.commands().len(), 2);
}

#[tokio::test]
async fn build_prunes_checkouts_whose_root_is_gone() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let worktree = test.folder.0.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let removed = test.build(&runner, &worktree, false).await.unwrap();
    let kept = test.build(&runner, &test.root(), false).await.unwrap();
    assert!(removed.artifact.exists());

    std::fs::remove_dir_all(&worktree).unwrap();
    let again = test.build(&runner, &test.root(), false).await.unwrap();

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
async fn failed_build_prunes_too() {
    let test = Strategy::new();
    let worktree = test.folder.0.join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    let removed = test
        .build(&default_xcodebuild(), &worktree, false)
        .await
        .unwrap();
    std::fs::remove_dir_all(&worktree).unwrap();

    let failing = FakeProcessRunner::replying(|_| Reply::failure(65, "error"));
    assert!(test.build(&failing, &test.root(), false).await.is_err());
    assert!(
        !removed.artifact.exists(),
        "pruning doesn't depend on how this build went"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pruning_runs_while_xcode_builds() {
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
    test.build(&runner, &test.root(), false).await.unwrap();
    assert!(!*seen.lock().unwrap(), "it was gone before Xcode finished");
}

#[tokio::test]
async fn the_app_outlives_the_next_build() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let first = test.build(&runner, &test.root(), false).await.unwrap();
    let second = test.build(&runner, &test.root(), true).await.unwrap();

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
async fn sweeps_copies_of_the_app_older_than_a_day() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let old = test.build(&runner, &test.root(), false).await.unwrap();
    let recent = test.build(&runner, &test.root(), false).await.unwrap();
    let old_folder = old.artifact.parent().unwrap().to_path_buf();
    set_modified(&old_folder, SystemTime::now() - Duration::from_hours(25));

    let latest = test.build(&runner, &test.root(), false).await.unwrap();
    assert!(!old_folder.exists());
    assert!(recent.artifact.exists());
    assert!(latest.artifact.exists());
}

#[test]
fn one_root_is_one_checkout_however_it_is_spelled() {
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
    let mut names: Vec<String> = spellings
        .iter()
        .map(|spelling| Checkout::new(spelling, &test.builds()).name)
        .collect();
    names.dedup();
    assert_eq!(names.len(), 1, "{names:?}");
}

#[tokio::test]
async fn the_app_is_found_where_the_build_was_told_to_put_it() {
    let test = Strategy::new();
    let runner = default_xcodebuild();
    let ios = IosTarget::new(
        Container::Project("App.xcodeproj".into()),
        "App",
        "dev.crampet.app",
    )
    .with_configuration("Staging Release");
    let build = test
        .strategy(&runner)
        .build(&AppTarget::Ios(ios), &project(), &test.root(), false)
        .await
        .unwrap();
    assert!(runner.commands()[0].arguments.iter().any(|a| {
        a.starts_with("CONFIGURATION_BUILD_DIR=")
            && a.ends_with("/Build/Products/Staging Release-iphonesimulator/")
    }));
    assert!(build.artifact.exists());
}

#[test]
fn unreadable_app_is_build_failed_not_a_foundation_error() {
    use std::os::unix::fs::PermissionsExt;
    let test = Strategy::new();
    let app = test.folder.0.join("Broken.app");
    let secret = app.join("locked");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(&secret, "x").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o0)).unwrap();

    let error = fingerprint(&app).unwrap_err();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(error.code, Code::BuildFailed);
    assert!(error.message.contains("locked"));
}

#[test]
fn architecture_follows_the_hardware_not_the_build_of_crampet() {
    assert_eq!(
        Architecture::new(true),
        Architecture::Arm64,
        "also for an x86_64 process in Rosetta"
    );
    assert_eq!(Architecture::new(false), Architecture::X86_64);
    assert_eq!(
        XcodeBuildStrategy::host_architecture(),
        Architecture::host().as_str()
    );
}

#[tokio::test]
async fn failed_build_is_build_failed_with_the_log() {
    let test = Strategy::new();
    let failing =
        FakeProcessRunner::replying(|_| Reply::failure(65, "error: cannot find 'Sesion' in scope"));
    let error = test.build(&failing, &test.root(), false).await.unwrap_err();
    assert_eq!(error.code, Code::BuildFailed);
    assert!(error.message.contains("scheme `App`"));
    let log = PathBuf::from(error.hint.unwrap().replace("Full log: ", ""));
    assert!(std::fs::read_to_string(&log).unwrap().contains("'Sesion'"));

    test.build(&default_xcodebuild(), &test.root(), false)
        .await
        .unwrap();
    assert!(!log.exists(), "a good build drops the old log");
}

#[tokio::test]
async fn missing_xcode_is_toolchain_missing() {
    let test = Strategy::new();
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(72, "xcrun: error: unable to find utility \"xcodebuild\"")
    });
    let error = test.build(&runner, &test.root(), false).await.unwrap_err();
    assert_eq!(error.code, Code::ToolchainMissing);
}

#[tokio::test]
async fn app_with_another_bundle_id_is_build_failed() {
    let test = Strategy::new();
    let runner = fake_xcodebuild(
        "dev.crampet.other",
        Arc::new(|| "code".into()),
        Arc::new(|_| {}),
    );
    let error = test.build(&runner, &test.root(), false).await.unwrap_err();
    assert_eq!(error.code, Code::BuildFailed);
    assert!(
        error.message.contains("`App.app` (dev.crampet.other)"),
        "{}",
        error.message
    );
    assert!(error.hint.unwrap().contains("bundleId"));
}
