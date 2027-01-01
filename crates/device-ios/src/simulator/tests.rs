use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crampet_device::{
    Appearance, DeviceClaim, DeviceId, DeviceLifecycle, DeviceLocale, DeviceSettings, DeviceSpec,
    DeviceState, HeldDevices, LogLevel, OsVersion, StatusBar,
};
use crampet_primitives::error::Code;
use crampet_primitives::{Permission, SystemService, permission};
use crampet_processes::{ProcessCommand, RunningProcess};

use super::crashes::IpsReport;
use super::parse_simctl_timestamp;
use super::{Runtime, SimctlLifecycle, device_state, devices_from_simctl_list};
use crate::available;
use crate::test_support::simctl_fixtures::{self, BOOTED_IPHONE_17, IPHONE_17_ON_IOS_26};
use crate::test_support::{FakeProcessRunner, FakeRunningProcess, Reply, SIGINT, Temporary, write};

fn device() -> DeviceId {
    DeviceId::new("U")
}

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

fn starts_with(command: &ProcessCommand, prefix: &[&str]) -> bool {
    command.arguments.len() >= prefix.len()
        && command.arguments.iter().zip(prefix).all(|(a, b)| a == b)
}

/// What `defaults read` prints for the global locale settings of a device in `locale`; `None` for
/// any other command.
fn locale(command: &ProcessCommand, locale: &str) -> Option<Reply> {
    let last_two = &command.arguments[command.arguments.len().saturating_sub(2)..];
    match last_two {
        [g, key] if g == "-g" && key == "AppleLocale" => Some(Reply::stdout(format!("{locale}\n"))),
        [g, key] if g == "-g" && key == "AppleLanguages" => Some(Reply::stdout(format!(
            "(\n    \"{}\"\n)\n",
            locale.replace('_', "-")
        ))),
        _ => None,
    }
}

/// The commands that read a device's locale.
fn locale_reads(id: &str) -> Vec<Vec<String>> {
    ["AppleLocale", "AppleLanguages"]
        .iter()
        .map(|key| strings(&["simctl", "spawn", id, "defaults", "read", "-g", key]))
        .collect()
}

/// Lists the fixture devices, each running in `en_US`.
fn listing_runner() -> FakeProcessRunner {
    FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else {
            locale(command, "en_US").unwrap_or_default()
        }
    })
}

/// Lists the fixture devices and runtimes, creates `NEW`, and runs each device in `en_US`.
fn creating_runner() -> FakeProcessRunner {
    FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list", "-j", "runtimes"]) {
            Reply::stdout(simctl_fixtures::runtimes())
        } else if starts_with(command, &["simctl", "list", "-j", "devicetypes"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else if command.arguments.get(1).is_some_and(|a| a == "create") {
            Reply::stdout("NEW\n")
        } else {
            locale(command, "en_US").unwrap_or_default()
        }
    })
}

/// A lifecycle whose claims don't outlive the test, and the folder that holds them.
fn claiming(runner: &FakeProcessRunner) -> (SimctlLifecycle, Temporary) {
    let claims = Temporary::folder("crampet-claims");
    let lifecycle = SimctlLifecycle::new(runner.clone()).with_claims_directory(&claims.0);
    (lifecycle, claims)
}

fn keyboard_write() -> Vec<String> {
    strings(&[
        "simctl",
        "spawn",
        "U",
        "defaults",
        "write",
        "com.apple.keyboard.preferences",
        "AutomaticMinimizationEnabled",
        "-bool",
        "NO",
    ])
}

fn overrides(file: &Path) -> BTreeMap<String, bool> {
    let jobs = plist::Value::from_file(file).unwrap().into_dictionary();
    let jobs = jobs.unwrap().into_iter();
    jobs.map(|(job, off)| (job, off.as_boolean().unwrap()))
        .collect()
}

/// A Mac with the fixture's simulators and the one Crampet makes to go without services, once
/// it's created. launchd says the overrides file's jobs are off.
fn reduced_runner(folder: &Path) -> FakeProcessRunner {
    reduced_runner_whose_launchd(folder, Reply::stdout)
}

/// `answers` is given what launchd would say.
fn reduced_runner_whose_launchd(
    folder: &Path,
    answers: impl Fn(String) -> Reply + Send + Sync + 'static,
) -> FakeProcessRunner {
    let file = folder.join("com.apple.CoreSimulator.SimDevice.NEW/disabled.plist");
    let state = std::sync::Mutex::new(None::<&str>);
    FakeProcessRunner::replying(move |command| {
        let mut state = state.lock().unwrap();
        let arguments: Vec<&str> = command.arguments.iter().map(String::as_str).collect();
        match arguments[1..] {
            ["list", "-j", "runtimes"] => Reply::stdout(simctl_fixtures::runtimes()),
            ["list", ..] => {
                let mut list: serde_json::Value =
                    serde_json::from_str(simctl_fixtures::devices()).unwrap();
                if let Some(state) = *state {
                    let runtime = "com.apple.CoreSimulator.SimRuntime.iOS-27-0";
                    let device = serde_json::json!({
                        "udid": "NEW", "name": "Crampet iPhone 17 (iOS 27.0, fewer services)",
                        "state": state, "isAvailable": true,
                        "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
                    });
                    let devices = list["devices"][runtime].as_array_mut().unwrap();
                    devices.push(device);
                }
                Reply::stdout(list.to_string())
            }
            ["create", ..] => {
                *state = Some("Shutdown");
                Reply::stdout("NEW\n")
            }
            ["boot", "NEW"] => {
                *state = Some("Booted");
                Reply::default()
            }
            ["shutdown", "NEW"] => {
                *state = Some("Shutdown");
                Reply::default()
            }
            ["spawn", "NEW", "launchctl", ..] => {
                let off = if file.exists() {
                    overrides(&file)
                } else {
                    BTreeMap::new()
                };
                let line = |(job, off): (&String, &bool)| {
                    format!(
                        "\"{job}\" => {}\n",
                        if *off { "disabled" } else { "enabled" }
                    )
                };
                answers(off.iter().map(line).collect())
            }
            _ => locale(command, "en_US").unwrap_or_default(),
        }
    })
}

fn without(service: SystemService) -> DeviceSpec {
    DeviceSpec::model("iPhone 17", None).without_services(BTreeSet::from([service]))
}

/// Another session boots the simulator while this one waits for its claim.
#[derive(Debug)]
struct BootedMeanwhile(SimctlLifecycle);

#[async_trait::async_trait]
impl HeldDevices for BootedMeanwhile {
    async fn take(&self, id: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        self.0.simctl(&["boot", id.as_str()]).await.unwrap();
        None
    }
}

/// Holds every device asked for, noting which.
#[derive(Default)]
struct Holding(std::sync::Mutex<Vec<DeviceId>>);

#[async_trait::async_trait]
impl HeldDevices for Holding {
    async fn take(&self, device: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        self.0.lock().unwrap().push(device.clone());
        Some(Arc::new(()))
    }
}

// Listing

#[tokio::test]
async fn the_ios_devices_are_listed_with_their_runtime_and_the_unavailable_can_be_skipped() {
    // Given simctl's list of iOS and watchOS devices, one unavailable
    let lifecycle = SimctlLifecycle::new(listing_runner());

    // When all and the available ones are listed
    let devices = lifecycle.list().await.unwrap();
    let usable = available(&lifecycle).await.unwrap();

    // Then only iOS devices come back, and `available` drops one
    assert_eq!(devices.len(), 4);
    assert!(devices.iter().all(|d| d.os_name == "iOS"));
    let booted = devices
        .iter()
        .find(|d| d.id == DeviceId::new(BOOTED_IPHONE_17))
        .unwrap();
    assert_eq!(booted.name, "iPhone 17");
    assert_eq!(booted.state, DeviceState::Booted);
    assert!(booted.is_available);
    assert_eq!(booted.os_version, OsVersion::parse("27.0").unwrap());
    assert_eq!(usable.len(), 3);
    assert!(usable.iter().all(|d| d.is_available));
}

#[test]
fn a_devices_model_is_its_device_types_name() {
    // Given a renamed device, and one whose type the list doesn't name
    // Only the device's name ends its line; the device type's is followed by a comma.
    let json = simctl_fixtures::devices()
        .replace("\"name\": \"iPhone 17 Pro\"\n", "\"name\": \"My phone\"\n");

    // When the list is decoded
    let devices = devices_from_simctl_list(json.as_bytes()).unwrap();

    // Then the model comes from the type, else from the device's own name
    let renamed = devices.iter().find(|d| d.name == "My phone").unwrap();
    assert_eq!(renamed.model, "iPhone 17 Pro");
    let unknown = devices.iter().find(|d| d.name == "iPhone 16").unwrap();
    assert_eq!(unknown.model, "iPhone 16");
}

#[test]
fn simctl_states_map_to_device_states() {
    // Given every state simctl prints, and one it may add
    for (state, expected) in [
        ("Booted", DeviceState::Booted),
        ("Booting", DeviceState::Booting),
        ("Shutdown", DeviceState::Shutdown),
        ("Shutting Down", DeviceState::ShuttingDown),
        ("Creating", DeviceState::Unknown),
    ] {
        // When / Then each maps
        assert_eq!(device_state(state), expected, "{state}");
    }
}

#[test]
fn a_runtime_identifier_gives_its_os_and_version() {
    // Given runtime identifiers, two of them malformed
    for (identifier, expected) in [
        (
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0",
            Some(("iOS", "27.0")),
        ),
        (
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-0",
            Some(("watchOS", "11.0")),
        ),
        (
            "com.apple.CoreSimulator.SimRuntime.xrOS-2-0",
            Some(("xrOS", "2.0")),
        ),
        ("com.apple.CoreSimulator.SimRuntime.iOS", None),
        ("iOS-beta", None),
    ] {
        // When it's parsed
        let parsed = Runtime::parse(identifier);

        // Then it gives the OS and version, or nothing
        let parsed = parsed.map(|runtime| (runtime.os_name, runtime.version));
        let expected =
            expected.map(|(os, version)| (os.to_owned(), OsVersion::parse(version).unwrap()));
        assert_eq!(parsed, expected, "{identifier}");
    }
}

#[tokio::test]
async fn a_list_that_doesnt_decode_is_an_internal_error() {
    // Given a simctl that prints no JSON
    let runner = FakeProcessRunner::replying(|_| Reply::stdout("not json"));

    // When devices are listed
    let error = SimctlLifecycle::new(runner).list().await.unwrap_err();

    // Then it fails rather than listing none
    assert_eq!(error.code, Code::Internal);
}

#[tokio::test]
async fn no_available_device_says_how_to_get_one() {
    // Given a Mac with no simulators
    let runner = FakeProcessRunner::replying(|_| Reply::stdout(r#"{"devices":{}}"#));

    // When an available one is asked for
    let error = available(&SimctlLifecycle::new(runner)).await.unwrap_err();

    // Then the hint says how to install a runtime
    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(
        error.hint.as_deref(),
        Some(
            "Install an iOS runtime in Xcode › Settings › Components, or with \
             `xcodebuild -downloadPlatform iOS`."
        )
    );
}

// Commands

#[tokio::test]
async fn launch_passes_arguments_and_prefixes_the_environment() {
    // Given an argument and a variable for the app
    let runner = FakeProcessRunner::default();
    let arguments = strings(&["-crampetSkipLogin"]);
    let environment = HashMap::from([("CRAMPET_SEED".to_owned(), "42".to_owned())]);

    // When it's launched
    SimctlLifecycle::new(runner.clone())
        .launch(APP_ID, &device(), &arguments, &environment)
        .await
        .unwrap();

    // Then simctl gets the argument, and the variable under its child prefix
    let command = &runner.commands()[0];
    assert_eq!(command.executable, Path::new("/usr/bin/xcrun"));
    assert_eq!(
        command.arguments,
        strings(&[
            "simctl",
            "launch",
            "--terminate-running-process",
            "U",
            APP_ID,
            "-crampetSkipLogin",
        ])
    );
    assert_eq!(
        command.environment.iter().collect::<Vec<_>>(),
        [(&"SIMCTL_CHILD_CRAMPET_SEED".to_owned(), &"42".to_owned())]
    );
}

#[tokio::test]
async fn app_and_power_commands_are_simctls() {
    // Given a lifecycle
    let runner = FakeProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());

    // When an app is installed, removed and stopped, a URL opened and the device shut down
    lifecycle
        .install(Path::new("/tmp/My App.app"), &device())
        .await
        .unwrap();
    lifecycle.uninstall("com.example", &device()).await.unwrap();
    lifecycle.terminate("com.example", &device()).await.unwrap();
    lifecycle
        .open_url("sample://pay?amount=5", &device())
        .await
        .unwrap();
    lifecycle.shutdown(&device()).await.unwrap();

    // Then each is one simctl command
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "install", "U", "/tmp/My App.app"]),
            strings(&["simctl", "uninstall", "U", "com.example"]),
            strings(&["simctl", "terminate", "U", "com.example"]),
            strings(&["simctl", "openurl", "U", "sample://pay?amount=5"]),
            strings(&["simctl", "shutdown", "U"]),
        ]
    );
}

#[tokio::test]
async fn a_screenshot_is_read_from_a_temporary_file_that_is_removed() {
    // Given a simctl that writes the file it's given: it does even when asked for `-`
    let runner = FakeProcessRunner::new(|command| {
        std::fs::write(command.arguments.last().unwrap(), "PNG").unwrap();
        Ok(Reply::default())
    });

    // When a screenshot is taken
    let png = SimctlLifecycle::new(runner.clone())
        .screenshot(&device())
        .await
        .unwrap();

    // Then its bytes come back and the file is gone
    assert_eq!(png, b"PNG");
    let arguments = &runner.xcrun_arguments()[0];
    assert_eq!(
        arguments[..5],
        strings(&["simctl", "io", "U", "screenshot", "--type=png"])
    );
    let file = PathBuf::from(arguments.last().unwrap());
    assert_eq!(file.extension().unwrap(), "png");
    assert!(!file.exists(), "The temporary file is removed");
}

#[tokio::test]
async fn commands_that_find_their_work_done_succeed() {
    // Given a simctl that says it's already booted, shut down and has nothing to terminate
    let runner = FakeProcessRunner::replying(|command| match command.arguments[1].as_str() {
        "list" => Reply::stdout(simctl_fixtures::devices()),
        "boot" => Reply::failure(149, "Unable to boot device in current state: Booted"),
        "bootstatus" => Reply::default(),
        "spawn" => locale(command, "en_US").unwrap_or_default(),
        "shutdown" => Reply::failure(149, "Unable to shutdown device in current state: Shutdown"),
        _ => Reply::failure(3, "found nothing to terminate"),
    });
    let (lifecycle, _claims) = claiming(&runner);

    // When each is asked for; the device is listed as shut down but booted by then
    let booted = lifecycle
        .boot(&DeviceSpec::id(DeviceId::new(IPHONE_17_ON_IOS_26)), &())
        .await;
    let shut_down = lifecycle.shutdown(&device()).await;
    let terminated = lifecycle.terminate("com.example", &device()).await;

    // Then none fails
    booted.unwrap();
    shut_down.unwrap();
    terminated.unwrap();
}

#[tokio::test]
async fn another_failure_is_process_failed_with_simctls_message() {
    // Given a simctl that knows no such device
    let runner = FakeProcessRunner::replying(|_| Reply::failure(149, "Invalid device: NOPE"));

    // When it's shut down
    let error = SimctlLifecycle::new(runner)
        .shutdown(&DeviceId::new("NOPE"))
        .await
        .unwrap_err();

    // Then the error carries the command and what it printed
    assert_eq!(error.code, Code::ProcessFailed);
    for part in ["Invalid device: NOPE", "simctl shutdown NOPE"] {
        assert!(error.message.contains(part), "{}", error.message);
    }
}

// Booting

#[tokio::test]
async fn boot_prefers_the_booted_device_and_only_waits() {
    // Given a booted iPhone 17 and a shut down one on an older iOS
    let runner = listing_runner();
    let (lifecycle, _claims) = claiming(&runner);

    // When an iPhone 17 is booted
    let spec = DeviceSpec::model("iPhone 17", None);
    let device = lifecycle.boot(&spec, &()).await.unwrap().info;

    // Then the booted one is taken, without a `boot`
    assert_eq!(device.id, DeviceId::new(BOOTED_IPHONE_17));
    assert_eq!(device.state, DeviceState::Booted);
    let mut expected = vec![
        strings(&["simctl", "list", "-j", "devicetypes", "devices"]),
        strings(&["simctl", "bootstatus", BOOTED_IPHONE_17, "-b"]),
    ];
    expected.extend(locale_reads(BOOTED_IPHONE_17));
    assert_eq!(runner.xcrun_arguments(), expected);
}

#[tokio::test]
async fn boot_writes_another_locale_and_reboots() {
    // Given a booted device in en_AU, which lists as shut down once told to
    let id = BOOTED_IPHONE_17;
    // Shut down from the second listing after `shutdown`.
    let listings = AtomicUsize::new(0);
    let runner = FakeProcessRunner::replying(move |command| {
        if starts_with(command, &["simctl", "list"]) {
            let listing = listings.fetch_add(1, Ordering::SeqCst);
            return Reply::stdout(if listing < 2 {
                simctl_fixtures::devices().to_owned()
            } else {
                simctl_fixtures::devices().replace(r#""state": "Booted""#, r#""state": "Shutdown""#)
            });
        }
        locale(command, "en_AU").unwrap_or_default()
    });
    let (lifecycle, _claims) = claiming(&runner);

    // When it's booted in de-DE
    let spec =
        DeviceSpec::model("iPhone 17", None).with_locale(DeviceLocale::new("de-DE").unwrap());
    lifecycle.boot(&spec, &()).await.unwrap();

    // Then the locale is written and the device shut down and booted again
    let defaults = |rest: &[&str]| {
        let mut all = strings(&["simctl", "spawn", id, "defaults"]);
        all.extend(strings(rest));
        all
    };
    // Waiting for the shutdown reads only the devices.
    let list = strings(&["simctl", "list", "-j", "devices"]);
    assert_eq!(
        runner.xcrun_arguments()[4..],
        [
            defaults(&["write", "-g", "AppleLanguages", "-array", "de-DE"]),
            defaults(&["write", "-g", "AppleLocale", "-string", "de_DE"]),
            strings(&["simctl", "shutdown", id]),
            list.clone(),
            list,
            strings(&["simctl", "boot", id]),
            strings(&["simctl", "bootstatus", id, "-b"]),
        ]
    );
}

#[tokio::test]
async fn boot_in_the_locale_the_device_has_doesnt_reboot() {
    // Given a booted device in en_AU
    let runner = FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else {
            locale(command, "en_AU").unwrap_or_default()
        }
    });
    let (lifecycle, _claims) = claiming(&runner);

    // When it's booted in en_AU
    let spec =
        DeviceSpec::model("iPhone 17", None).with_locale(DeviceLocale::new("en_AU").unwrap());
    lifecycle.boot(&spec, &()).await.unwrap();

    // Then there's only the list, the wait and the two reads
    assert_eq!(runner.xcrun_arguments().len(), 4);
}

#[tokio::test]
async fn boot_honours_the_os_version_and_boots_a_shut_down_device() {
    // Given the same two iPhone 17s
    let runner = listing_runner();
    let (lifecycle, _claims) = claiming(&runner);

    // When the one on iOS 26 is asked for
    let spec = DeviceSpec::model("iPhone 17", OsVersion::parse("26"));
    let device = lifecycle.boot(&spec, &()).await.unwrap().info;

    // Then it's booted
    assert_eq!(device.id, DeviceId::new(IPHONE_17_ON_IOS_26));
    assert_eq!(device.state, DeviceState::Booted);
    assert!(device.os_version.matches(&OsVersion::new(vec![26])));
    let mut expected = vec![
        strings(&["simctl", "boot", IPHONE_17_ON_IOS_26]),
        strings(&["simctl", "bootstatus", IPHONE_17_ON_IOS_26, "-b"]),
    ];
    expected.extend(locale_reads(IPHONE_17_ON_IOS_26));
    assert_eq!(runner.xcrun_arguments()[1..], expected);
}

// Creating

#[tokio::test]
async fn boot_creates_the_model_on_the_newest_matching_runtime() {
    // Given no iPhone 18 simulator
    let runner = creating_runner();
    let (lifecycle, _claims) = claiming(&runner);

    // When one is booted
    let spec = DeviceSpec::model("iPhone 18", None);
    let device = lifecycle.boot(&spec, &()).await.unwrap().info;

    // Then it's created under Crampet's name, on iOS 27
    assert_eq!(device.id, DeviceId::new("NEW"));
    assert_eq!(device.name, "Crampet iPhone 18 (iOS 27.0)");
    assert_eq!(device.model, "iPhone 18");
    assert_eq!(device.state, DeviceState::Booted);
    assert_eq!(
        runner.xcrun_arguments()[..4],
        [
            strings(&["simctl", "list", "-j", "devicetypes", "devices"]),
            strings(&["simctl", "list", "-j", "runtimes"]),
            strings(&[
                "simctl",
                "create",
                "Crampet iPhone 18 (iOS 27.0)",
                "com.apple.CoreSimulator.SimDeviceType.iPhone-18",
                "com.apple.CoreSimulator.SimRuntime.iOS-27-0",
            ]),
            strings(&["simctl", "boot", "NEW"]),
        ]
    );
}

#[tokio::test]
async fn boot_creates_the_model_on_the_runtime_the_os_version_names() {
    // Given an iPhone Air, which iOS 26.5 and the newer 27.0 both run
    let runner = creating_runner();
    let (lifecycle, _claims) = claiming(&runner);

    // When iOS 26 is asked for
    let spec = DeviceSpec::model("iPhone Air", OsVersion::parse("26"));
    lifecycle.boot(&spec, &()).await.unwrap();

    // Then it's created on 26.5
    let arguments = runner.xcrun_arguments();
    let create = arguments
        .iter()
        .find(|a| a.get(1).is_some_and(|c| c == "create"))
        .unwrap();
    assert_eq!(
        create.last().unwrap(),
        "com.apple.CoreSimulator.SimRuntime.iOS-26-5"
    );
}

#[tokio::test]
async fn a_device_that_cant_be_had_is_not_found_with_what_to_do() {
    // Given specs no simulator or runtime can satisfy
    for (name, spec, message, hint) in [
        (
            "a runtime that isn't installed",
            DeviceSpec::model("iPhone 18", OsVersion::parse("28")),
            "No iOS 28 simulator runtime is installed",
            "xcodebuild -downloadPlatform iOS -buildVersion 28",
        ),
        (
            "a model the runtime doesn't run",
            DeviceSpec::model("iPhone 18", OsVersion::parse("26")),
            r#"Xcode has no "iPhone 18" simulator for iOS 26"#,
            "Models: iPhone Air, iPhone 17",
        ),
        (
            "an id no simulator has",
            DeviceSpec::id(DeviceId::new("5478ACAC-F153-4E6F-B206-C5D46A505ADB")),
            "",
            "iPhone 17 (iOS 27.0)",
        ),
    ] {
        let (lifecycle, _claims) = claiming(&creating_runner());

        // When it's booted
        let error = lifecycle.boot(&spec, &()).await.unwrap_err();

        // Then the error says why and what there is instead
        assert_eq!(error.code, Code::DeviceNotFound, "{name}");
        assert!(error.message.contains(message), "{name}: {}", error.message);
        let shown = error.hint.unwrap();
        assert!(shown.contains(hint), "{name}: {shown}");
    }
}

#[tokio::test]
async fn boot_takes_over_a_claim_this_process_holds() {
    // Given a holder that hands over any simulator, as a kept driver's does
    let runner = listing_runner();
    let (lifecycle, claims) = claiming(&runner);
    let held = Holding::default();

    // When an iPhone 17 is booted
    let spec = DeviceSpec::model("iPhone 17", None);
    lifecycle.boot(&spec, &held).await.unwrap();

    // Then it's asked for the simulator the spec names, and no new claim is made
    assert_eq!(*held.0.lock().unwrap(), [DeviceId::new(BOOTED_IPHONE_17)]);
    // Claiming it would stop the kept driver as one left behind.
    let looked_for_drivers = |command: &ProcessCommand| command.executable.ends_with("ps");
    assert!(!runner.commands().iter().any(looked_for_drivers));
    assert_eq!(std::fs::read_dir(&claims.0).unwrap().count(), 0);
}

#[tokio::test]
async fn delete_created_leaves_the_users_simulators_and_those_in_use() {
    // Given one simulator named as Crampet names its own, and one only alike
    let listing = simctl_fixtures::devices()
        .replace(
            "\"name\": \"iPhone 17 Pro\"\n",
            "\"name\": \"Crampet iPhone 17 Pro (iOS 27.0)\"\n",
        )
        .replace(
            "\"state\": \"Booted\",\n        \"name\": \"iPhone 17\"",
            "\"state\": \"Booted\",\n        \"name\": \"Crampet 157\"",
        );
    assert!(listing.contains("Crampet 157"));
    let runner = FakeProcessRunner::replying(move |command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(listing.clone())
        } else {
            Reply::default()
        }
    });
    let (lifecycle, _claims) = claiming(&runner);

    // When Crampet's are deleted
    let deleted = lifecycle.delete_created().await.unwrap();

    // Then only that one goes, without a shutdown as it's listed shut down
    let id = "866227F1-511D-4B77-88E5-98BC6C7F6461";
    assert_eq!(
        deleted.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
        [DeviceId::new(id)]
    );
    assert_eq!(
        runner.xcrun_arguments()[1..],
        [strings(&["simctl", "delete", id])]
    );

    // When it's claimed by a session and deleted again
    let _in_use = lifecycle.claim(&deleted[0].id).await.unwrap();
    let error = lifecycle.delete_created().await.unwrap_err();

    // Then it's refused, having only listed
    assert_eq!(error.code, Code::DeviceUnavailable);
    assert_eq!(runner.xcrun_arguments().len(), 3);
}

// Services

/// A Mac where Crampet can make a simulator without services, and the folders it needs.
struct Reduced {
    runner: FakeProcessRunner,
    lifecycle: SimctlLifecycle,
    folder: Temporary,
    _claims: Temporary,
}

impl Reduced {
    fn new() -> Self {
        let folder = Temporary::folder("crampet-overrides");
        let runner = reduced_runner(&folder.0);
        let (lifecycle, claims) = claiming(&runner);
        let lifecycle = lifecycle.with_overrides_directory(&folder.0);
        Self {
            runner,
            lifecycle,
            folder,
            _claims: claims,
        }
    }

    /// How many times simctl was asked to create, boot and shut down.
    fn power(&self) -> (usize, usize, usize) {
        let commands = self.runner.xcrun_arguments();
        let count = |verb: &str| commands.iter().filter(|a| a[1] == verb).count();
        (count("create"), count("boot"), count("shutdown"))
    }

    fn overrides_file(&self) -> PathBuf {
        let simulator = "com.apple.CoreSimulator.SimDevice.NEW";
        self.folder.0.join(simulator).join("disabled.plist")
    }
}

#[tokio::test]
async fn services_are_turned_off_on_a_simulator_of_crampets_and_only_there() {
    // Given a booted iPhone 17 of the user's
    let mac = Reduced::new();
    let siri = without(SystemService::Siri);

    // When a project without Siri boots
    let booted = mac.lifecycle.boot(&siri, &()).await.unwrap();

    // Then Crampet makes its own simulator for it
    assert_eq!(booted.info.id, DeviceId::new("NEW"));
    assert_eq!(booted.info.model, "iPhone 17");
    assert_eq!(booted.services_off, siri.services_off);
    assert_eq!(mac.power(), (1, 1, 0));
    drop(booted);

    // When it boots again
    let booted = mac.lifecycle.boot(&siri, &()).await.unwrap();

    // Then the simulator is used as it is
    assert_eq!(booted.services_off, siri.services_off);
    assert_eq!(mac.power(), (1, 1, 0));
    drop(booted);

    // When a project without push boots
    let push = without(SystemService::Push);
    let booted = mac.lifecycle.boot(&push, &()).await.unwrap();

    // Then the services are set again, which takes a boot
    assert_eq!(booted.info.id, DeviceId::new("NEW"));
    assert_eq!(booted.services_off, push.services_off);
    assert_eq!(mac.power(), (1, 2, 1));
    let jobs = overrides(&mac.overrides_file());
    assert!(jobs["com.apple.apsd"]);
    assert!(!jobs["com.apple.siriactionsd"], "on again");
    drop(booted);

    // When a project that says nothing about services boots
    let spec = DeviceSpec::model("iPhone 17", None);
    let device = mac.lifecycle.boot(&spec, &()).await.unwrap();

    // Then it keeps to the user's
    assert_eq!(device.info.id, DeviceId::new(BOOTED_IPHONE_17));
    assert!(device.services_off.is_empty());
}

#[tokio::test]
async fn a_simulator_picked_by_its_id_keeps_its_services() {
    // Given a simulator without Siri
    let mac = Reduced::new();
    let siri = without(SystemService::Siri);
    drop(mac.lifecycle.boot(&siri, &()).await.unwrap());

    // When it's picked by id, asking for push off
    let spec = DeviceSpec::id(DeviceId::new("NEW"))
        .without_services(BTreeSet::from([SystemService::Push]));
    let booted = mac.lifecycle.boot(&spec, &()).await.unwrap();

    // Then it says what's off and isn't rebooted
    assert_eq!(booted.services_off, siri.services_off);
    assert_eq!(mac.power().2, 0);
}

#[tokio::test]
async fn services_change_only_once_a_simulator_booted_meanwhile_is_shut_down() {
    // Given another session that boots the simulator while this one waits for its claim
    let mac = Reduced::new();
    let held = BootedMeanwhile(SimctlLifecycle::new(mac.runner.clone()));
    let push = without(SystemService::Push);

    // When it boots without push
    let booted = mac.lifecycle.boot(&push, &held).await.unwrap();

    // Then it's shut down and booted again with the services set
    assert_eq!(booted.services_off, push.services_off);
    let commands = mac.runner.xcrun_arguments();
    let power: Vec<&str> = commands
        .iter()
        .map(|arguments| arguments[1].as_str())
        .filter(|verb| ["boot", "shutdown"].contains(verb))
        .collect();
    assert_eq!(power, ["boot", "shutdown", "boot"]);
}

#[tokio::test]
async fn trouble_turning_services_off_fails_no_boot_and_says_what_stayed_on() {
    type Launchd = fn(String) -> Reply;
    let honest: Launchd = Reply::stdout;

    // Given overrides that can't be written or are damaged, and a launchd that won't help
    for (name, overrides, damaged, launchd, turned_off) in [
        (
            "the overrides folder is a file",
            "file",
            false,
            honest,
            false,
        ),
        (
            "launchd says nothing is off",
            "",
            false,
            (|_| Reply::default()) as Launchd,
            false,
        ),
        (
            "launchd doesn't answer",
            "",
            false,
            (|_| Reply::failure(1, "busy")) as Launchd,
            true,
        ),
        ("the overrides file is damaged", "", true, honest, true),
    ] {
        let folder = Temporary::folder("crampet-overrides");
        std::fs::write(folder.0.join("file"), "").unwrap();
        if damaged {
            let file = "com.apple.CoreSimulator.SimDevice.NEW/disabled.plist";
            write(&folder.0, file, "<plist><dict><key>");
        }
        let directory = folder.0.join(overrides);
        let runner = reduced_runner_whose_launchd(&directory, launchd);
        let (lifecycle, _claims) = claiming(&runner);
        let lifecycle = lifecycle.with_overrides_directory(&directory);
        let siri = without(SystemService::Siri);
        let expected = if turned_off {
            siri.services_off.clone()
        } else {
            BTreeSet::new()
        };

        // When it boots, and again once booted
        for boot in ["booting it", "already booted"] {
            let booted = lifecycle.boot(&siri, &()).await.unwrap();

            // Then each run says which services are off
            assert_eq!(booted.services_off, expected, "{name}, {boot}");
        }
    }
}

// Settings and permissions

#[tokio::test]
async fn prepare_sets_appearance_and_status_bar() {
    // Given a dark appearance and a clean status bar
    let runner = FakeProcessRunner::default();
    let settings = DeviceSettings {
        appearance: Some(Appearance::Dark),
        status_bar: Some(StatusBar::clean()),
        prevents_system_prompts: None,
    };

    // When the device is prepared
    SimctlLifecycle::new(runner.clone())
        .prepare(&device(), &settings)
        .await
        .unwrap();

    // Then both are set, and keyboard minimization switched off
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "ui", "U", "appearance", "dark"]),
            strings(&[
                "simctl",
                "status_bar",
                "U",
                "override",
                "--time",
                "9:41",
                "--batteryLevel",
                "100",
                "--batteryState",
                "charged",
                "--wifiMode",
                "active",
                "--wifiBars",
                "3",
                "--cellularMode",
                "active",
                "--cellularBars",
                "4",
                "--dataNetwork",
                "wifi",
            ]),
            keyboard_write(),
        ]
    );
}

#[tokio::test]
async fn preventing_system_prompts_switches_password_auto_fill() {
    let auto_fill = |value: &str| {
        strings(&[
            "simctl",
            "spawn",
            "U",
            "defaults",
            "write",
            "com.apple.WebUI",
            "AutoFillPasswords",
            "-bool",
            value,
        ])
    };

    // Given prompts prevented, allowed, and not mentioned
    for (prevents, expected) in [
        (Some(true), vec![auto_fill("NO"), keyboard_write()]),
        (Some(false), vec![auto_fill("YES"), keyboard_write()]),
        (None, vec![keyboard_write()]),
    ] {
        let runner = FakeProcessRunner::default();
        let settings = DeviceSettings {
            prevents_system_prompts: prevents,
            ..DeviceSettings::default()
        };

        // When the device is prepared
        SimctlLifecycle::new(runner.clone())
            .prepare(&device(), &settings)
            .await
            .unwrap();

        // Then auto fill is switched only if mentioned
        assert_eq!(runner.xcrun_arguments(), expected, "{prevents:?}");
    }
}

#[tokio::test]
async fn permissions_are_set_through_privacy() {
    // Given each permission state
    let runner = FakeProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());

    for (permission, state, verb, service) in [
        (
            Permission::PhotosAddOnly,
            permission::State::Granted,
            "grant",
            "photos-add",
        ),
        (
            Permission::LocationAlways,
            permission::State::Denied,
            "revoke",
            "location-always",
        ),
        (
            Permission::Contacts,
            permission::State::NotDetermined,
            "reset",
            "contacts",
        ),
    ] {
        // When it's set
        lifecycle
            .set_permission(permission, state, "app", &device())
            .await
            .unwrap();

        // Then simctl gets its verb and service
        let sent = runner.xcrun_arguments().pop().unwrap();
        let expected = strings(&["simctl", "privacy", "U", verb, service, "app"]);
        assert_eq!(sent, expected);
    }
}

#[tokio::test]
async fn permissions_simctl_cant_set_are_unsupported() {
    // Given permissions `simctl privacy` has no service for
    for permission in [Permission::Camera, Permission::Notifications] {
        let runner = FakeProcessRunner::default();

        // When one is granted
        let error = SimctlLifecycle::new(runner.clone())
            .set_permission(permission, permission::State::Granted, "app", &device())
            .await
            .unwrap_err();

        // Then it's refused without running anything
        assert_eq!(error.code, Code::Unsupported);
        assert_eq!(runner.commands(), []);
    }
}

// Video

#[tokio::test]
async fn video_starts_once_simctl_says_so_and_stops_with_sigint() {
    // Given a recorder that writes its file when interrupted
    let file = Temporary::path("video");
    let video = file.0.with_extension("mp4");
    let written = video.clone();
    let runner = FakeProcessRunner::starting(move |_, output| {
        std::fs::write(output.unwrap(), "Recording started\n").unwrap();
        let written = written.clone();
        Ok(Box::new(FakeRunningProcess::on_signal(move |signal| {
            if signal == SIGINT {
                let _ = std::fs::write(&written, "video");
            }
        })) as Box<dyn RunningProcess>)
    });

    // When a recording is started and stopped
    let recording = SimctlLifecycle::new(runner.clone())
        .start_video(&device(), &video)
        .await
        .unwrap();
    recording.stop().await.unwrap();

    // Then simctl recorded into the file
    assert_eq!(
        runner.xcrun_arguments(),
        [strings(&[
            "simctl",
            "io",
            "U",
            "recordVideo",
            "--codec=h264",
            "--force",
            &video.to_string_lossy(),
        ])]
    );
    assert_eq!(std::fs::read(&video).unwrap(), b"video");
    let _ = std::fs::remove_file(&video);
}

#[tokio::test]
async fn video_that_exits_before_starting_fails() {
    // Given a recorder that says why and exits
    let runner = FakeProcessRunner::starting(|_, output| {
        std::fs::write(output.unwrap(), "Invalid device: U\n").unwrap();
        let process = FakeRunningProcess::default();
        process.exit.finish(1);
        Ok(Box::new(process) as Box<dyn RunningProcess>)
    });

    // When a recording is started
    let started = SimctlLifecycle::new(runner)
        .start_video(&device(), Path::new("/tmp/never.mp4"))
        .await;

    // Then the error carries what it printed
    let Err(error) = started else {
        panic!("started");
    };
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(error.message.contains("Invalid device"));
}

#[tokio::test]
async fn video_with_no_file_fails_on_stop() {
    // Given a recording that writes nothing
    let runner = FakeProcessRunner::starting(|_, output| {
        std::fs::write(output.unwrap(), "Recording started\n").unwrap();
        Ok(Box::new(FakeRunningProcess::default()) as Box<dyn RunningProcess>)
    });
    let file = Temporary::path("video");
    let recording = SimctlLifecycle::new(runner)
        .start_video(&device(), &file.0.with_extension("mp4"))
        .await
        .unwrap();

    // When it's stopped
    let error = recording.stop().await.unwrap_err();

    // Then there is no video to report
    assert_eq!(error.code, Code::ProcessFailed);
}

// App logs

const APP_INFO: &str = r#"{
    ApplicationType = User;
    CFBundleExecutable = SampleApp;
    CFBundleIdentifier = "dev.crampet.fixtures.sampleapp";
}"#;

const LOG_SHOW: &str = concat!(
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:10.000000+1000","messageType":"Default","#,
    r#""subsystem":"com.apple.UIKit","category":"","eventMessage":"Too early","processID":1}"#,
    "\n",
    r#"{"eventType":"activityCreateEvent","timestamp":"2026-10-03 12:44:17.000000+1000","#,
    r#""messageType":"","subsystem":"","category":"","eventMessage":"activity","processID":1}"#,
    "\n",
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:17.158324+1000","messageType":"Default","#,
    r#""subsystem":"com.apple.UIKit","category":"BackgroundTask","#,
    r#""eventMessage":"Will invalidate assertion","processID":1}"#,
    "\n",
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:18.000000+1000","messageType":"Error","#,
    r#""subsystem":"dev.crampet.fixtures.sampleapp","category":"app","#,
    r#""eventMessage":"Launched variant=baseline","processID":1}"#,
    "\n",
    r#"{"count":4,"finished":1}"#,
);

#[tokio::test]
async fn the_apps_log_is_read_since_a_moment() {
    // Given a log with an older line, an activity and a summary
    let since = parse_simctl_timestamp("2026-10-03 12:44:16.000000+1000").unwrap();
    let runner = FakeProcessRunner::replying(|command| match command.arguments[1].as_str() {
        "appinfo" => Reply::stdout(APP_INFO),
        _ => Reply::stdout(LOG_SHOW),
    });

    // When the app's log is read
    let lines = SimctlLifecycle::new(runner.clone())
        .app_logs(APP_ID, &device(), since)
        .await
        .unwrap();

    // Then it's asked for by the app's process name
    let epoch = since.duration_since(UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "appinfo", "U", APP_ID]),
            strings(&[
                "simctl",
                "spawn",
                "U",
                "log",
                "show",
                "--style",
                "ndjson",
                "--info",
                "--start",
                &format!("@{epoch}"),
                "--predicate",
                r#"process == "SampleApp""#,
            ]),
        ]
    );
    // Then only the log lines since then are kept, system ones marked
    let messages: Vec<&str> = lines.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(
        messages,
        ["Will invalidate assertion", "Launched variant=baseline"]
    );
    let levels: Vec<LogLevel> = lines.iter().map(|l| l.level).collect();
    assert_eq!(levels, [LogLevel::Notice, LogLevel::Error]);
    let system: Vec<bool> = lines.iter().map(|l| l.is_system).collect();
    assert_eq!(system, [true, false]);
    assert_eq!(lines[1].subsystem.as_deref(), Some(APP_ID));
    assert_eq!(lines[1].category.as_deref(), Some("app"));
}

#[tokio::test]
async fn logs_of_an_app_that_isnt_installed_fail() {
    // Given an `appinfo` with nothing in it
    let runner = FakeProcessRunner::replying(|_| Reply::stdout("{\n}"));

    // When the app's log is read
    let error = SimctlLifecycle::new(runner)
        .app_logs("nope", &device(), std::time::SystemTime::now())
        .await
        .unwrap_err();

    // Then it says the app is missing
    assert!(error.message.contains("isn't installed"));
}

#[test]
fn simctl_timestamps_parse_with_their_offset() {
    // Given the log's and the crash report's spellings, and junk
    let epoch = |text: &str| {
        parse_simctl_timestamp(text).map(|at| at.duration_since(UNIX_EPOCH).unwrap().as_secs())
    };

    // When / Then each gives its moment
    for (text, expected) in [
        ("2026-10-03 12:44:16.158324+1000", Some(1_790_995_456)),
        ("2026-10-03 12:44:16.3111 +1000", Some(1_790_995_456)),
        ("2026-10-03 02:44:16.000-0500", Some(1_791_013_456)),
        ("yesterday", None),
    ] {
        assert_eq!(epoch(text), expected, "{text}");
    }
}

// Crash reports

/// A trimmed `.ips` report, shaped like the ones the simulator writes.
fn ips(app: &str, device: &str, time: &str, asi: bool) -> String {
    let asi = if asi {
        r#","asi":{"libswiftCore.dylib":["SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings"]}"#
    } else {
        ""
    };
    format!(
        concat!(
            r#"{{"app_name":"SampleApp","timestamp":"{time}","bug_type":"309","bundleID":"{app}"}}"#,
            "\n",
            r#"{{"captureTime":"{time}","coalitionName":"com.apple.CoreSimulator.SimDevice.{device}","#,
            r#""exception":{{"type":"EXC_BREAKPOINT","signal":"SIGTRAP"}},"#,
            r#""termination":{{"indicator":"Trace/BPT trap: 5"}}{asi},"faultingThread":0,"#,
            r#""threads":[{{"frames":[{{"symbol":"$ss17_assertionFailure","imageIndex":0}},"#,
            r#"{{"imageIndex":1}},{{"symbol":"-[UIView _addSubview:]","imageIndex":2}}]}}],"#,
            r#""usedImages":[{{"name":"libswiftCore.dylib"}},{{"name":"SampleApp.debug.dylib"}},"#,
            r#"{{"name":"UIKitCore"}}]}}"#,
        ),
        time = time,
        app = app,
        device = device,
        asi = asi
    )
}

const CRASH_TIME: &str = "2026-10-03 12:44:16.3111 +1000";

#[tokio::test]
async fn the_apps_crashes_on_this_simulator_are_found() {
    // Given reports of another simulator, another app, an earlier time and other kinds
    let directory = Temporary::folder("crashes");
    let write =
        |name: &str, contents: &str| std::fs::write(directory.0.join(name), contents).unwrap();
    write("SampleApp-1.ips", &ips(APP_ID, "U", CRASH_TIME, true));
    write(
        "SampleApp-2.ips",
        &ips(APP_ID, "OTHER", "2026-10-03 12:45:00.0 +1000", true),
    );
    write(
        "Other-3.ips",
        &ips("com.example.other", "U", CRASH_TIME, true),
    );
    write(
        "SampleApp-0.ips",
        &ips(APP_ID, "U", "2026-10-03 11:00:00.0 +1000", true),
    );
    write("intelligencetasksd.ips", "{\"bug_type\":\"211\"}\n{}");
    write("notes.txt", "not a report");
    let since = parse_simctl_timestamp("2026-10-03 12:00:00.0 +1000").unwrap();
    let lifecycle = SimctlLifecycle::new(FakeProcessRunner::default())
        .with_crash_reports_directory(&directory.0);

    // When the app's reports are read
    let reports = lifecycle
        .crash_reports(APP_ID, &device(), since)
        .await
        .unwrap();

    // Then only this crash comes back, symbolised as far as the report goes
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.file.file_name().unwrap(), "SampleApp-1.ips");
    assert_eq!(
        report.exception.as_deref(),
        Some("EXC_BREAKPOINT (SIGTRAP)")
    );
    assert_eq!(
        report.reason.as_deref(),
        Some("SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings")
    );
    assert_eq!(
        report.frames,
        [
            "$ss17_assertionFailure (libswiftCore.dylib)",
            "? (SampleApp.debug.dylib)",
            "-[UIView _addSubview:] (UIKitCore)",
        ]
    );

    // When the one crash is awaited
    let start = Instant::now();
    let awaited = lifecycle
        .crash_report(APP_ID, &device(), since)
        .await
        .unwrap();

    // Then one already written comes back at once
    assert_eq!(awaited.as_ref(), Some(report));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn without_a_runtime_message_the_reason_is_the_termination() {
    // Given a report with no `asi`
    let data = ips(APP_ID, "U", CRASH_TIME, false);

    // When it's parsed
    let parsed = IpsReport::parse(data.as_bytes(), Path::new("/tmp/x.ips")).unwrap();

    // Then the signal is the reason
    assert_eq!(parsed.device, Some(DeviceId::new("U")));
    assert_eq!(parsed.report.reason.as_deref(), Some("Trace/BPT trap: 5"));
}
