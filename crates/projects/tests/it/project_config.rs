//! Reading and writing `crampet.yaml`, and changing its agents and services.

use std::time::Duration;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Platform, SystemService};
use crampet_projects::ProjectConfig;
use crampet_projects::config::{
    Agent, AgentProgram, AgentRole, Agents, Budget, Change, Container, HealMode, Interruption,
    IosDevice, Screenshots, Services, ServicesChange,
};

/// A config that sets every key to something other than its default, in canonical form.
const FULL_CONFIG: &str = r#"crampet: 0
project:
  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
targets:
  ios:
    workspace: App/App.xcworkspace
    scheme: App Staging
    configuration: Release
    bundleId: com.example.app.staging
device:
  locale: de_DE
  ios: { model: iPhone 17 Pro, os: "27.0" }
environments:
  local: {}
  staging: { vars: [TEST_USER_EMAIL], secrets: [TEST_USER_PASSWORD, CARD_PIN] }
defaults:
  timeoutMs: 15000
  verificationRuns: 5
  retries: 2
interruptions:
  - title: "Enjoying App?"
    buttons: ["Not Now", "Rate"]
    press: "Not Now"
  - title: "New: dark mode"
    press: "OK"
evidence:
  screenshots: every-step
healing:
  mode: auto
  autoApply: { maxOps: 3, allowedOps: [selector, fallback, override], minConfidence: 0.95 }
agents:
  planner:
    agent: claude
    model: haiku
  operator:
    model: claude-sonnet-5-5
    budget: { maxTurns: 100, maxUsd: 7.5, maxMinutes: 30 }
  healer:
    budget: { maxUsd: 1.5 }
dangerousLabels: ["Delete account", "Pay now"]
"#;

/// The least a config can say.
const MINIMAL_CONFIG: &str = "crampet: 0
project:
  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
targets:
  ios:
    project: App.xcodeproj
    scheme: App
    bundleId: com.example.app
";

/// The two lines every config starts with.
const HEADER: &str = "crampet: 0\nproject:\n  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301\n";

fn read(yaml: &str) -> Result<ProjectConfig, CrampetError> {
    ProjectConfig::from_yaml_text(yaml, None)
}

fn minimal(extra: &str) -> String {
    format!("{MINIMAL_CONFIG}{extra}")
}

fn header(extra: &str) -> String {
    format!("{HEADER}{extra}")
}

/// Invalid configs, and what the error says, naming the place.
#[expect(clippy::too_many_lines, reason = "one row per refusal")]
fn refusals() -> Vec<(String, &'static str)> {
    vec![
        // Strictness (D17)
        (
            minimal("timeout: 5"),
            "crampet.yaml:9:1: Unknown key `timeout` in the config",
        ),
        (
            // `os` replaced `runtime` (#199).
            minimal("device:\n  ios: { model: iPhone 17, runtime: \"27\" }"),
            "crampet.yaml:10:28: Unknown key `runtime` in an iOS device",
        ),
        (
            MINIMAL_CONFIG.replace("scheme: App", "scheme: App\n    sdk: iphoneos"),
            "crampet.yaml:8:5: Unknown key `sdk` in an iOS target",
        ),
        (
            minimal("targets: {}"),
            "`targets` appears twice in the same mapping",
        ),
        (
            header("targets:\n  android: { module: app }"),
            "crampet.yaml:5:3: `android` isn't supported yet",
        ),
        (
            "crampet: 1\ntargets: {}".to_owned(),
            "crampet.yaml:1:10: This Crampet reads config format 0, not 1",
        ),
        (
            minimal("evidence: { screenshots: always }"),
            "`always` isn't a screenshots setting",
        ),
        (
            minimal("healing: { mode: yes }"),
            "crampet.yaml:9:18: `yes` isn't a heal mode",
        ),
        (
            minimal("healing:\n  autoApply: { allowedOps: [selector, rewrite] }"),
            "crampet.yaml:10:39: `rewrite` isn't a heal change",
        ),
        (
            minimal("agents:\n  surgeon: {}"),
            "crampet.yaml:10:3: `surgeon` isn't an agent role",
        ),
        (
            minimal("agents:\n  triage: { agent: codex }"),
            "crampet.yaml:10:20: `codex` isn't an agent",
        ),
        (
            minimal("agents:\n  default: { model: opus }"),
            "crampet.yaml:10:14: Unknown key `model` in the agents' default",
        ),
        (
            minimal("agents:\n  operator: { budget: { maxDollars: 3 } }"),
            "crampet.yaml:10:25: Unknown key `maxDollars` in a budget",
        ),
        (
            minimal("defaults: { timeoutMs: soon }"),
            "crampet.yaml:9:24: Expected a whole number, found text `soon`",
        ),
        (
            minimal("interruptions: { title: Rate }"),
            "crampet.yaml:9:16: Expected a list, found a mapping",
        ),
        (HEADER.to_owned(), "`targets` is missing"),
        (
            "crampet: 0\ntargets: {}".to_owned(),
            "crampet.yaml:1:1: `project` is missing",
        ),
        (
            header("  name: App"),
            "crampet.yaml:4:3: Unknown key `name` in project",
        ),
        (
            "crampet: 0\nproject: { id: my-app }".to_owned(),
            "crampet.yaml:2:16: `my-app` isn't a UUID",
        ),
        (
            String::new(),
            "crampet.yaml: The crampet.yaml file is empty",
        ),
        (
            minimal("environments:\n  staging/eu: {}"),
            "crampet.yaml:10:3: `staging/eu` isn't an environment name",
        ),
        (
            minimal("environments:\n  staging: { vars: [API-HOST] }"),
            "crampet.yaml:10:12: `API-HOST` isn't a variable name",
        ),
        (
            minimal("environments:\n  staging: { vars: [PIN], secrets: [PIN] }"),
            "crampet.yaml:10:12: `PIN` is both a variable and a secret",
        ),
        // Invariants
        (
            header("targets: {}"),
            "crampet.yaml:4:10: `targets` names no platform",
        ),
        (
            MINIMAL_CONFIG.replace("project: App.xcodeproj", "scheme: App"),
            "`scheme` appears twice",
        ),
        (
            MINIMAL_CONFIG.replace("project: App.xcodeproj", "workspace: A\n    project: B"),
            "crampet.yaml:6:5: An iOS target needs exactly one of `project`, `workspace`",
        ),
        (
            minimal("interruptions:\n  - title: Rate\n    buttons: [Later]\n    press: Rate"),
            "crampet.yaml:12:12: `Rate` isn't one of the prompt's buttons (Later)",
        ),
        (
            minimal("defaults: { verificationRuns: 0 }"),
            "at least one verification run",
        ),
        (minimal("defaults: { retries: -1 }"), "Retries must be 0"),
        (
            minimal("defaults: { timeoutMs: 0 }"),
            "The timeout must be positive",
        ),
        (
            minimal("healing: { autoApply: { minConfidence: 2 } }"),
            "`minConfidence` must be between 0 and 1",
        ),
        (
            minimal("agents:\n  operator: { budget: { maxTurns: 0 } }"),
            "A budget's limits must be positive",
        ),
        (
            minimal("agents:\n  triage: { budget: { maxUsd: 1 } }"),
            "crampet.yaml:10:21: The triage is a single call; it has no budget",
        ),
    ]
}

#[test]
fn every_key_is_read() {
    // Given a config that sets every key
    let text = FULL_CONFIG;

    // When it's read
    let config = read(text).unwrap();

    // Then each section has what it says
    assert_target(&config);
    assert_settings(&config);
    assert_agents(config.agents());
    assert_eq!(config.dangerous_labels, ["Delete account", "Pay now"]);
}

fn assert_target(config: &ProjectConfig) {
    let ios = config.targets.ios.as_ref().unwrap();
    assert_eq!(
        ios.container,
        Container::Workspace("App/App.xcworkspace".to_owned())
    );
    assert_eq!(ios.scheme, "App Staging");
    assert_eq!(ios.configuration, "Release");
    assert_eq!(ios.bundle_id, "com.example.app.staging");
    assert_eq!(config.targets.platforms(), vec![Platform::Ios]);
}

fn assert_settings(config: &ProjectConfig) {
    assert_eq!(config.device.locale, "de_DE");
    assert_eq!(
        config.device.ios,
        Some(IosDevice {
            model: "iPhone 17 Pro".to_owned(),
            os: Some("27.0".to_owned()),
            services: Services::default(),
        })
    );
    assert_eq!(config.environments["local"].secrets, Vec::<String>::new());
    assert_eq!(config.environments["staging"].vars, ["TEST_USER_EMAIL"]);
    assert_eq!(
        config.environments["staging"].secrets,
        ["TEST_USER_PASSWORD", "CARD_PIN"]
    );
    assert_eq!(config.defaults.timeout, Duration::from_secs(15));
    assert_eq!(config.defaults.verification_runs, 5);
    assert_eq!(config.defaults.retries, 2);

    assert_eq!(
        config.interruptions,
        vec![
            Interruption::new(
                "Enjoying App?",
                Some(vec!["Not Now".to_owned(), "Rate".to_owned()]),
                "Not Now"
            )
            .unwrap(),
            Interruption::new("New: dark mode", None, "OK").unwrap(),
        ]
    );
    assert_eq!(config.evidence.screenshots, Screenshots::EveryStep);
    assert_eq!(config.healing.mode, HealMode::Auto);
    assert_eq!(config.healing.auto_apply.max_ops, 3);
    assert_eq!(
        config.healing.auto_apply.allowed_ops,
        [Change::Selector, Change::Fallback, Change::Override]
    );
    assert!((config.healing.auto_apply.min_confidence - 0.95).abs() < f64::EPSILON);
}

fn assert_agents(agents: &Agents) {
    assert_eq!(
        agents.get(AgentRole::Planner),
        Agent::new(
            AgentRole::Planner,
            Some(AgentProgram::Claude),
            Some("haiku".to_owned()),
            None
        )
        .unwrap()
    );
    assert_eq!(agents.program(AgentRole::Operator), AgentProgram::Claude);
    assert_eq!(
        agents.get(AgentRole::Operator).model.as_deref(),
        Some("claude-sonnet-5-5")
    );
    assert_eq!(
        agents.get(AgentRole::Operator).budget,
        Some(Budget::new(100, 7.5, Duration::from_mins(30)).unwrap())
    );
    // A budget that sets one limit keeps the role's others (Q10).
    assert_eq!(
        agents.get(AgentRole::Healer).budget,
        Some(Budget::new(40, 1.5, Duration::from_mins(10)).unwrap())
    );
    assert_eq!(
        agents.get(AgentRole::Triage),
        AgentRole::Triage.default_agent()
    );
}

#[test]
fn a_canonical_config_is_written_back_unchanged() {
    // Given a config with every key, and one with the fewest
    for text in [FULL_CONFIG, MINIMAL_CONFIG] {
        // When read and written
        let config = read(text).unwrap();

        // Then the text is the same
        assert_eq!(config.yaml(), text);
        assert_eq!(read(&config.yaml()).unwrap(), config);
    }
}

#[test]
fn defaults_match_the_decisions() {
    // When a minimal config is read
    let config = read(MINIMAL_CONFIG).unwrap();

    // Then every default is the owner's
    assert_eq!(config.targets.ios.as_ref().unwrap().configuration, "Debug");
    assert_eq!(config.device.locale, "en_US"); // D29
    assert_eq!(config.device.ios, None);
    assert!(config.environments.is_empty());
    assert_eq!(config.defaults.timeout, Duration::from_secs(10)); // D14
    assert_eq!(config.defaults.verification_runs, 3);
    assert_eq!(config.interruptions, []);
    assert_eq!(config.evidence.screenshots, Screenshots::Divergence); // D26
    assert_eq!(config.healing.mode, HealMode::Propose); // Q5
    assert_eq!(config.healing.auto_apply.max_ops, 2);
    assert_eq!(
        config.healing.auto_apply.allowed_ops,
        [Change::Selector, Change::Fallback, Change::WaitFor]
    );
    assert!((config.healing.auto_apply.min_confidence - 0.9).abs() < f64::EPSILON);
    // Q10
    let authoring = config.agents().get(AgentRole::Operator).budget.unwrap();
    assert_eq!(authoring.max_turns, 80);
    assert!((authoring.max_usd - 5.0).abs() < f64::EPSILON);
    assert_eq!(authoring.max_time, Duration::from_mins(20));
    let heal = config.agents().get(AgentRole::Healer).budget.unwrap();
    assert_eq!(heal.max_turns, 40);
    assert!((heal.max_usd - 2.0).abs() < f64::EPSILON);
    assert_eq!(heal.max_time, Duration::from_mins(10));
    for role in [
        AgentRole::Planner,
        AgentRole::Synthesizer,
        AgentRole::Triage,
    ] {
        assert_eq!(config.agents().get(role).model, None);
        assert_eq!(config.agents().get(role).budget, None);
    }
    assert_eq!(config.dangerous_labels, Vec::<String>::new());
}

#[test]
fn a_default_written_out_is_left_out_again() {
    // When a config spells out defaults
    let explicit = read(&minimal(
        "device: { locale: en_US }
defaults: { timeoutMs: 10000, verificationRuns: 3, retries: 0 }
evidence: { screenshots: divergence }
healing: { mode: propose, autoApply: { maxOps: 2 } }
agents:
  default: { agent: claude }
  operator: { budget: { maxTurns: 80 } }
  triage: {}
",
    ))
    .unwrap();

    // Then it's the minimal config, and is written as it
    assert_eq!(explicit, read(MINIMAL_CONFIG).unwrap());
    assert_eq!(explicit.yaml(), MINIMAL_CONFIG);
}

#[test]
fn an_invalid_config_is_refused_naming_the_place() {
    // Given a config per rule
    for (yaml, message) in refusals() {
        // When read; Then it's `CONFIG_INVALID`, naming the place
        match read(&yaml) {
            Ok(_) => panic!("Read an invalid config; expected: {message}"),
            Err(error) => {
                assert_eq!(error.code, Code::ConfigInvalid, "{message}: {error}");
                assert!(
                    error.message.contains(message),
                    "expected `{message}` in `{}`",
                    error.message
                );
            }
        }
    }
}

#[test]
fn only_a_declared_environment_can_be_selected() {
    // Given two environments
    let config = read(&minimal(
        "environments:\n  local: {}\n  staging: { secrets: [PIN] }\n",
    ))
    .unwrap();

    // When / Then a declared one is found
    assert_eq!(config.environment("staging").unwrap().secrets, ["PIN"]);

    // And a misspelt one is refused, listing them
    let error = config.environment("stagign").unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(error.message, "No environment `stagign` in crampet.yaml");
    assert_eq!(error.hint.as_deref(), Some("Use one of: local, staging"));
}

#[test]
fn a_refusal_starts_with_the_source_file() {
    // When a named file doesn't read
    let error = ProjectConfig::from_yaml_text(&minimal("nope: 1"), Some(".crampet/crampet.yaml"))
        .unwrap_err();

    // Then the message starts with its name, line and column
    assert!(
        error.message.starts_with(".crampet/crampet.yaml:9:1:"),
        "{}",
        error.message
    );
}

/// #197
#[test]
fn setting_a_role_keeps_its_budget_and_the_other_roles() {
    // Given an operator with a budget and a planner
    let budget = Budget::new(10, 1.0, Duration::from_mins(1)).unwrap();
    let agents = Agents::new(
        [
            (
                AgentRole::Operator,
                Agent::new(
                    AgentRole::Operator,
                    None,
                    Some("haiku".to_owned()),
                    Some(budget),
                )
                .unwrap(),
            ),
            (
                AgentRole::Planner,
                Agent::new(AgentRole::Planner, None, Some("opus".to_owned()), None).unwrap(),
            ),
        ]
        .into(),
        AgentProgram::Claude,
    );

    // When the operator's model is set
    let changed = agents.setting(
        AgentRole::Operator,
        Some(AgentProgram::Claude),
        Some("claude-opus-5-5".to_owned()),
    );

    // Then only its model changes
    assert_eq!(
        changed.get(AgentRole::Operator).model.as_deref(),
        Some("claude-opus-5-5")
    );
    assert_eq!(
        changed.get(AgentRole::Operator).program,
        Some(AgentProgram::Claude)
    );
    assert_eq!(changed.get(AgentRole::Operator).budget, Some(budget));
    assert_eq!(
        changed.get(AgentRole::Planner).model.as_deref(),
        Some("opus")
    );

    // And setting nothing puts a role back to its default
    let reset = changed.setting(AgentRole::Planner, None, None);
    assert_eq!(
        reset.get(AgentRole::Planner),
        AgentRole::Planner.default_agent()
    );
}

#[test]
fn the_agents_are_written_as_their_section_alone() {
    // When / Then the defaults write nothing
    assert_eq!(Agents::default().yaml(), "");

    // And a changed role writes only itself
    let agents = Agents::default().setting(AgentRole::Triage, None, Some("opus".to_owned()));
    assert_eq!(agents.yaml(), "agents:\n  triage:\n    model: opus\n");
}

fn with_services(services: &str) -> Result<ProjectConfig, CrampetError> {
    read(&minimal(&format!(
        "device:\n  ios: {{ model: iPhone 17, services: {services} }}\n"
    )))
}

#[test]
fn services_are_written_back_as_they_were_read() {
    // Given services that turn something off
    for services in [
        "{ off: [widgets, siri] }",
        "{ fast: true }",
        "{ fast: true, keep: [push, photos] }",
    ] {
        // When read and written
        let config = with_services(services).unwrap();

        // Then they're kept
        assert!(
            config.yaml().contains(&format!("services: {services}")),
            "{}",
            config.yaml()
        );
        assert_eq!(read(&config.yaml()).unwrap(), config);
    }

    // And services that turn nothing off are left out
    for all_on in ["{}", "{ off: [] }", "{ fast: false }"] {
        assert!(!with_services(all_on).unwrap().yaml().contains("services"));
    }
}

#[test]
fn services_that_contradict_themselves_are_refused() {
    // Given contradictory or unknown services
    for (services, at) in [
        ("{ fast: true, off: [siri] }", "already"),
        ("{ keep: [siri] }", "`keep` is for"),
        ("{ off: [sirri] }", "sirri"),
    ] {
        // When read
        let error = with_services(services).unwrap_err();

        // Then the refusal says which
        assert_eq!(error.code, Code::ConfigInvalid);
        assert!(error.message.contains(at), "{}", error.message);
    }
}

#[test]
fn a_service_turns_on_and_off_in_either_mode() {
    // Given fast mode and the default
    let siri = SystemService::Siri;
    let fast = Services::fast();
    assert_eq!(fast.off().len(), SystemService::ALL.len());

    // When / Then fast mode can keep a service on, and drop it again
    let kept = fast.clone().setting(siri, true);
    assert!(kept.is_fast() && kept.is_on(siri));
    assert_eq!(kept.setting(siri, false), fast);

    // And the default can turn one off, and on again
    let without = Services::default().setting(siri, false);
    assert_eq!(without.off().into_iter().collect::<Vec<_>>(), [siri]);
    assert_eq!(without.setting(siri, true), Services::default());
}

#[test]
fn choosing_the_mode_its_already_in_keeps_the_choices() {
    // Given both modes, each with a choice
    let fast = Services::fast().setting(SystemService::Push, true);
    let some_off = Services::default().setting(SystemService::Siri, false);
    let mode =
        |is_fast, services: &Services| ServicesChange::FastMode(is_fast).applied(services.clone());

    // When / Then the same mode keeps it
    assert_eq!(mode(true, &fast), fast);
    assert_eq!(mode(false, &some_off), some_off);

    // And the other mode starts afresh
    assert_eq!(mode(true, &some_off), Services::fast());
    assert_eq!(mode(false, &fast), Services::default());
}

#[test]
fn services_need_a_pinned_simulator() {
    // When services are set with no simulator pinned
    let error = read(MINIMAL_CONFIG)
        .unwrap()
        .with_services(&ServicesChange::Replace(Services::fast()))
        .unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::ConfigInvalid);
}
