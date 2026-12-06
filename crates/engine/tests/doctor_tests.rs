//! `DoctorTests.swift`: `doctor`'s checks against a fake probe, each one passing and each one
//! failing. `anErrorThatIsntACrampetErrorShowsItsDescription` has no Rust counterpart: a probe
//! fails only with a `CrampetError`. The two that read the live adapters and the engine's
//! description are in the engine's own tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceInfo, DeviceState, OsVersion};
use crampet_engine::doctor::{
    BuiltWith, Check, ClaudeCodeInstall, Doctor, DoctorProbe, DoctorReport, DriverSources, Item,
    Origin, Requirement, Status, Verdict, WorkingSignIn, Xcode,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// Answers every probe from its fields, passing by default.
#[derive(Clone)]
struct FakeProbe {
    xcode: Result<Xcode, CrampetError>,
    simulators: Result<Vec<DeviceInfo>, CrampetError>,
    sources: Result<DriverSources, CrampetError>,
    driver_was_cached: Result<bool, CrampetError>,
    built_with: Result<BuiltWith, CrampetError>,
    claude_code: Result<ClaudeCodeInstall, CrampetError>,
    sign_in: Result<WorkingSignIn, CrampetError>,
}

fn simulator(os_version: &str) -> DeviceInfo {
    DeviceInfo {
        id: DeviceId::new(uuid::Uuid::new_v4().to_string().to_uppercase()),
        name: "iPhone 17".to_owned(),
        model: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::parse(os_version).unwrap(),
        state: DeviceState::Shutdown,
        is_available: true,
    }
}

fn xcode(version: &str, build: &str) -> Xcode {
    Xcode {
        developer_directory: PathBuf::from("/Applications/Xcode.app/Contents/Developer"),
        version: version.to_owned(),
        build_version: build.to_owned(),
    }
}

fn installed() -> DriverSources {
    let root = PathBuf::from("/opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver");
    DriverSources {
        products: Some(root.join("CrampetDriver.xctestrun")),
        root,
        origin: Origin::Share,
    }
}

impl Default for FakeProbe {
    fn default() -> Self {
        Self {
            xcode: Ok(xcode("27.0", "27A266a")),
            simulators: Ok(vec![
                simulator("27.0"),
                simulator("27.0"),
                simulator("26.4"),
            ]),
            sources: Ok(DriverSources {
                root: PathBuf::from("/Users/me/crampet"),
                origin: Origin::Checkout,
                products: None,
            }),
            driver_was_cached: Ok(true),
            built_with: Ok(BuiltWith {
                version: "27.0".to_owned(),
                build_version: "27A266a".to_owned(),
            }),
            claude_code: Ok(ClaudeCodeInstall {
                executable: PathBuf::from("/usr/local/bin/claude"),
                version: "2.1.289".to_owned(),
            }),
            sign_in: Ok(WorkingSignIn::ApiKey),
        }
    }
}

#[async_trait]
impl DoctorProbe for FakeProbe {
    async fn xcode(&self) -> Result<Xcode, CrampetError> {
        self.xcode.clone()
    }
    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.simulators.clone()
    }
    fn driver_location(&self) -> Result<DriverSources, CrampetError> {
        self.sources.clone()
    }
    async fn build_driver(&self, _: &DriverSources, _: &Xcode) -> Result<bool, CrampetError> {
        self.driver_was_cached.clone()
    }
    fn xcode_that_built(&self, _: &Path) -> Result<BuiltWith, CrampetError> {
        self.built_with.clone()
    }
    async fn claude_code(&self) -> Result<ClaudeCodeInstall, CrampetError> {
        self.claude_code.clone()
    }
    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        self.sign_in.clone()
    }
}

fn doctor(probe: &FakeProbe) -> Doctor {
    Doctor::new(Arc::new(probe.clone()))
}

async fn report(probe: &FakeProbe) -> DoctorReport {
    doctor(probe).report().await
}

fn check(report: &DoctorReport, item: Item) -> &Check {
    report
        .checks
        .iter()
        .find(|check| check.item == item)
        .unwrap()
}

fn error(code: Code, message: &str, hint: &str) -> CrampetError {
    CrampetError::new(code, message).with_hint(hint)
}

#[tokio::test]
async fn everything_passes() {
    let report = report(&FakeProbe::default()).await;
    assert_eq!(
        report.checks.iter().map(|c| c.item).collect::<Vec<_>>(),
        Item::ALL
    );
    assert!(
        report
            .checks
            .iter()
            .all(|c| c.status == Status::Passed && c.hint.is_none())
    );
    assert!(report.can_run() && report.all_passed() && !report.has_warnings());
    assert_eq!(check(&report, Item::Xcode).summary, "Xcode 27.0 (27A266a)");
    assert_eq!(
        check(&report, Item::Simulators).summary,
        "3 available: iOS 26.4 (1), iOS 27.0 (2)"
    );
    assert_eq!(
        check(&report, Item::DriverLocation).summary,
        "/Users/me/crampet: the checkout crampet was built in (no CRAMPET_DRIVER_SOURCES, none \
         installed next to crampet)"
    );
    assert_eq!(
        check(&report, Item::Driver).summary,
        "Built for this Xcode (cached)"
    );
    assert_eq!(
        check(&report, Item::ClaudeCode).summary,
        "2.1.289 at /usr/local/bin/claude"
    );
    assert_eq!(
        check(&report, Item::AgentSignIn).summary,
        "The Anthropic API key works"
    );
}

#[tokio::test]
async fn the_checks_stream_as_they_finish() {
    let mut run = doctor(&FakeProbe::default()).checks();
    let mut checks = Vec::new();
    while let Some(check) = run.next().await {
        checks.push(check);
    }

    assert_eq!(checks.len(), Item::ALL.len());
    assert_eq!(
        DoctorReport::unordered(checks),
        report(&FakeProbe::default()).await
    );
}

#[tokio::test]
async fn a_run_collects_its_checks_in_order() {
    let report_of_run = doctor(&FakeProbe::default()).checks().report().await;

    assert_eq!(
        report_of_run
            .checks
            .iter()
            .map(|c| c.item)
            .collect::<Vec<_>>(),
        Item::ALL
    );
    assert_eq!(report_of_run, report(&FakeProbe::default()).await);
}

#[tokio::test]
async fn skipped_checks_are_streamed_too() {
    let probe = FakeProbe {
        xcode: Err(CrampetError::new(Code::ToolchainMissing, "No Xcode")),
        ..FakeProbe::default()
    };
    let mut run = doctor(&probe).checks();
    let mut checks = Vec::new();
    while let Some(check) = run.next().await {
        checks.push(check);
    }

    assert_eq!(checks.len(), Item::ALL.len());
    let status = |item| checks.iter().find(|c| c.item == item).map(|c| c.status);
    assert_eq!(status(Item::Simulators), Some(Status::Skipped));
    assert_eq!(status(Item::Driver), Some(Status::Skipped));
}

#[tokio::test]
async fn the_verdict_separates_runs_from_agents() {
    let mut probe = FakeProbe::default();
    assert_eq!(report(&probe).await.verdict(), Verdict::Ready);

    probe.claude_code = Err(CrampetError::new(
        Code::AgentBackendUnavailable,
        "No claude",
    ));
    assert_eq!(report(&probe).await.verdict(), Verdict::ReadyForRuns);

    probe.xcode = Err(CrampetError::new(Code::ToolchainMissing, "No Xcode"));
    assert_eq!(report(&probe).await.verdict(), Verdict::NotReady);
}

#[tokio::test]
async fn no_xcode_skips_what_needs_it() {
    let probe = FakeProbe {
        xcode: Err(error(
            Code::ToolchainMissing,
            "xcode-select: error",
            "Install Xcode",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::Xcode).status, Status::Failed);
    assert_eq!(
        check(&report, Item::Xcode).hint.as_deref(),
        Some("Install Xcode")
    );
    assert_eq!(check(&report, Item::Simulators).status, Status::Skipped);
    assert_eq!(check(&report, Item::Driver).status, Status::Skipped);
    assert_eq!(check(&report, Item::Driver).summary, "Needs Xcode");
    assert_eq!(
        check(&report, Item::DriverLocation).status,
        Status::Passed,
        "needs no Xcode"
    );
    assert_eq!(check(&report, Item::AgentSignIn).status, Status::Passed);
    assert!(!report.can_run());
}

#[tokio::test]
async fn an_old_xcode_fails() {
    let probe = FakeProbe {
        xcode: Ok(Xcode {
            developer_directory: PathBuf::from("/x"),
            version: "26.4".to_owned(),
            build_version: "26E100".to_owned(),
        }),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    let xcode = check(&report, Item::Xcode);
    assert_eq!(xcode.status, Status::Failed);
    assert!(xcode.summary.contains("too old"));
    assert!(
        xcode
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("Install Xcode 27"))
    );
    assert_eq!(check(&report, Item::Driver).status, Status::Passed);
    assert!(!report.can_run());
}

#[tokio::test]
async fn no_available_simulator_fails() {
    let probe = FakeProbe {
        simulators: Err(error(
            Code::DeviceNotFound,
            "No iOS simulator is available",
            "Install an iOS runtime",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    let simulators = check(&report, Item::Simulators);
    assert_eq!(simulators.status, Status::Failed);
    assert_eq!(simulators.summary, "No iOS simulator is available");
    assert_eq!(simulators.hint.as_deref(), Some("Install an iOS runtime"));
    assert!(!report.can_run());
}

#[tokio::test]
async fn a_driver_that_doesnt_build_fails() {
    let probe = FakeProbe {
        driver_was_cached: Err(error(
            Code::BuildFailed,
            "Building CrampetDriver failed",
            "Full log: /x.log",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::Driver).status, Status::Failed);
    assert_eq!(
        check(&report, Item::Driver).hint.as_deref(),
        Some("Full log: /x.log")
    );
    assert!(!report.can_run());
}

#[tokio::test]
async fn no_driver_sources_fail_and_skip_the_build() {
    let probe = FakeProbe {
        sources: Err(error(
            Code::BuildFailed,
            "CrampetDriver's sources aren't in any of: /x",
            "Set CRAMPET_DRIVER_SOURCES to a Crampet checkout",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::DriverLocation).status, Status::Failed);
    assert_eq!(
        check(&report, Item::DriverLocation).hint.as_deref(),
        Some("Set CRAMPET_DRIVER_SOURCES to a Crampet checkout")
    );
    assert_eq!(check(&report, Item::Driver).status, Status::Skipped);
    assert_eq!(
        check(&report, Item::Driver).summary,
        "Needs Driver location"
    );
    assert!(!report.can_run());
}

#[tokio::test]
async fn a_driver_location_from_the_environment_says_so() {
    let probe = FakeProbe {
        sources: Ok(DriverSources {
            root: PathBuf::from("/src/crampet"),
            origin: Origin::Environment,
            products: None,
        }),
        ..FakeProbe::default()
    };
    assert_eq!(
        check(&report(&probe).await, Item::DriverLocation).summary,
        "/src/crampet: set by CRAMPET_DRIVER_SOURCES"
    );
}

#[tokio::test]
async fn an_installs_built_driver_says_so() {
    let probe = FakeProbe {
        sources: Ok(installed()),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(
        check(&report, Item::DriverLocation).summary,
        "/opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver: built driver installed next \
         to crampet, in ../share/crampet/driver"
    );
    assert_eq!(check(&report, Item::Driver).status, Status::Passed);
    assert_eq!(
        check(&report, Item::Driver).summary,
        "Built with Xcode 27.0 (27A266a), the selected one"
    );
}

/// It may still run, so doctor diagnoses (D55) without failing: runs aren't blocked.
#[tokio::test]
async fn a_built_driver_from_another_xcode_warns() {
    let probe = FakeProbe {
        sources: Ok(installed()),
        built_with: Ok(BuiltWith {
            version: "27.1".to_owned(),
            build_version: "27B5035e".to_owned(),
        }),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    let driver = check(&report, Item::Driver);
    assert_eq!(driver.status, Status::Warned);
    assert_eq!(
        driver.summary,
        "Built with Xcode 27.1 (27B5035e), but Xcode 27.0 (27A266a) is selected"
    );
    assert!(
        driver
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("CRAMPET_DRIVER_SOURCES"))
    );
    assert!(report.can_run() && report.all_passed() && report.has_warnings());
}

#[tokio::test]
async fn a_built_driver_that_doesnt_say_which_xcode_fails() {
    let probe = FakeProbe {
        sources: Ok(installed()),
        built_with: Err(error(
            Code::BuildFailed,
            "Info.plist doesn't say",
            "Reinstall crampet",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::Driver).status, Status::Failed);
    assert_eq!(
        check(&report, Item::Driver).hint.as_deref(),
        Some("Reinstall crampet")
    );
    assert!(!report.can_run());
}

#[tokio::test]
async fn a_fresh_driver_build_says_how_long_it_took() {
    let probe = FakeProbe {
        driver_was_cached: Ok(false),
        ..FakeProbe::default()
    };
    assert!(
        check(&report(&probe).await, Item::Driver)
            .summary
            .starts_with("Built for this Xcode in ")
    );
}

/// Agents aren't needed for runs (boundary 4): their checks fail without stopping them.
#[tokio::test]
async fn no_claude_code_fails_only_agents() {
    let probe = FakeProbe {
        claude_code: Err(error(
            Code::AgentBackendUnavailable,
            "`claude` isn't on PATH",
            "Install Claude Code",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::ClaudeCode).status, Status::Failed);
    assert_eq!(Item::ClaudeCode.requirement(), Requirement::Agents);
    assert_eq!(check(&report, Item::AgentSignIn).status, Status::Skipped);
    assert!(report.can_run());
    assert!(!report.all_passed());
}

#[tokio::test]
async fn a_sign_in_that_doesnt_answer_fails_only_agents() {
    let probe = FakeProbe {
        sign_in: Err(error(
            Code::AgentBackendUnavailable,
            "Not logged in",
            "Sign in again with `claude auth login`",
        )),
        ..FakeProbe::default()
    };
    let report = report(&probe).await;
    assert_eq!(check(&report, Item::AgentSignIn).status, Status::Failed);
    assert_eq!(
        check(&report, Item::AgentSignIn).hint.as_deref(),
        Some("Sign in again with `claude auth login`")
    );
    assert!(report.can_run());
    assert!(!report.all_passed());
}

#[tokio::test]
async fn a_claude_login_names_its_account_and_directory() {
    let account = vec!["me@example.com".to_owned(), "Claude Max".to_owned()];
    let mut probe = FakeProbe {
        sign_in: Ok(WorkingSignIn::ClaudeLogin {
            account: account.clone(),
            config_directory: None,
        }),
        ..FakeProbe::default()
    };
    assert_eq!(
        check(&report(&probe).await, Item::AgentSignIn).summary,
        "The Claude login (me@example.com, Claude Max) in ~/.claude works"
    );

    probe.sign_in = Ok(WorkingSignIn::ClaudeLogin {
        account,
        config_directory: Some(PathBuf::from("/tmp/agents/")),
    });
    assert!(
        check(&report(&probe).await, Item::AgentSignIn)
            .summary
            .ends_with("in /tmp/agents/ works")
    );
}

#[tokio::test]
async fn a_cloud_provider_is_named() {
    let probe = FakeProbe {
        sign_in: Ok(WorkingSignIn::CloudProvider("Amazon Bedrock".to_owned())),
        ..FakeProbe::default()
    };
    assert_eq!(
        check(&report(&probe).await, Item::AgentSignIn).summary,
        "Amazon Bedrock works"
    );
}
