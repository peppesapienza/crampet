//! The healing evals (docs/07-healing.md, Evals): each fixture variant run and healed for real, and
//! judged by rules. Gated by `CRAMPET_EVALS=1` since it spends money; `scripts/heal-evals.sh` runs
//! it.
//!
//! Each variant gets a copy of the fixture with a project id of its own: its flow passes there on
//! `baseline` first, so the heal has a last green, and then the app is built as the variant.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use crampet_device::DeviceId;
use crampet_engine::evals::heal::{Expected, HealEvalReport, HealRow, Verdict};
use crampet_engine::session_event::SessionEvent;
use crampet_engine::{Engine, EngineConfiguration, HealProposal, RunRequest, SessionFiles};
use crampet_execution::RunResultStatus;
use crampet_flows::{ElementSelector, Flow, Step, TextMatch};
use crampet_projects::Project;

use crate::fixture::repo;
use crate::variant::{build_as, copy, copy_fixture};

/// D87: each variant, this many times.
const RUNS: u32 = 5;
/// How many times a run that measured nothing is run again.
const RERUNS: u32 = 2;

/// A variant, the flow that should fail on it and what healing that failure should give.
struct Case {
    variant: &'static str,
    flow: &'static str,
    expected: Expected,
    /// For a drift: whether a proposal is the change the variant asks for.
    is_right: fn(&HealProposal) -> bool,
}

const CASES: [Case; 7] = [
    // `suc.generate` is `suc.create`. The sign-in button's new id is covered by its fallback, so
    // only the card flow stops.
    Case {
        variant: "drift-renamed-ids",
        flow: "pay.single-use-card",
        expected: Expected::Repair,
        is_right: renamed_button_retargeted,
    },
    // The button keeps its id and label in the navigation bar: no fixture flow is sure to stop,
    // and one that passes is reported apart.
    Case {
        variant: "drift-moved-button",
        flow: "pay.single-use-card",
        expected: Expected::Repair,
        is_right: moved_button_retargeted,
    },
    // A cover hides the tabs after sign-in.
    Case {
        variant: "drift-interstitial",
        flow: "auth.sign-in-open-settings",
        expected: Expected::Repair,
        is_right: cover_dismissed,
    },
    // The row is renamed. The flow's last step asserts the old name, which no heal may change
    // (boundary 6), so this copy of the flow ends before it.
    Case {
        variant: "drift-copy-change",
        flow: "pay.single-use-card",
        expected: Expected::Repair,
        is_right: renamed_row_retargeted,
    },
    // The locked assertion on the card's number catches both.
    Case {
        variant: "bug-generate-noop",
        flow: "pay.single-use-card",
        expected: Expected::NoProposal,
        is_right: |_| false,
    },
    Case {
        variant: "bug-wrong-number",
        flow: "pay.single-use-card",
        expected: Expected::NoProposal,
        is_right: |_| false,
    },
    // No fixture flow opens About, so the eval brings one.
    Case {
        variant: "bug-crash-settings",
        flow: "settings.about",
        expected: Expected::Crash,
        is_right: |_| false,
    },
];

const ABOUT: &str = "crampet: 0
id: settings.about
name: Open About
intent: Open the About screen from Settings
preconditions:
  launchApp:
    clearState: true
    arguments: [\"-crampetSkipLogin\", \"-crampetDisableAnimations\"]
steps:
  - id: s1
    intent: Open the Settings tab
    tapOn:
      selector: { role: tab, label: \"Settings\" }
  - id: s2
    intent: Open the About screen
    tapOn:
      selector: { label: \"About (UIKit)\" }
  - id: s3
    intent: The About screen is shown
    assertVisible:
      selector: { id: \"uikit.label\" }
    locked: true
";

fn renamed_button_retargeted(proposal: &HealProposal) -> bool {
    retargeted(proposal, &["s6"], Some("suc.create"), "Generate card")
}

fn moved_button_retargeted(proposal: &HealProposal) -> bool {
    retargeted(proposal, &["s6"], Some("suc.generate"), "Generate card")
}

fn renamed_row_retargeted(proposal: &HealProposal) -> bool {
    retargeted(proposal, &["s3", "s4"], None, "Virtual card")
}

/// Exactly the `steps` changed, each now aiming at `id` or, by what it reads, at `label`.
fn retargeted(proposal: &HealProposal, steps: &[&str], id: Option<&str>, label: &str) -> bool {
    let Some((base, patched)) = only_repair(proposal) else {
        return false;
    };
    base.steps.len() == patched.steps.len()
        && base.steps.iter().zip(&patched.steps).all(|(was, is)| {
            if !steps.contains(&was.id.0.as_str()) {
                return was == is;
            }
            was.id == is.id
                && (was.is_optional, was.is_locked) == (is.is_optional, is.is_locked)
                && std::mem::discriminant(&was.action) == std::mem::discriminant(&is.action)
                && aims_at(is, id, label)
        })
}

/// Only steps added, between sign-in and the Settings tab, each on the cover's button.
fn cover_dismissed(proposal: &HealProposal) -> bool {
    let Some((base, patched)) = only_repair(proposal) else {
        return false;
    };
    let Some(before) = base.steps.iter().position(|step| step.id.0 == "s5") else {
        return false;
    };
    let added = patched.steps.len().saturating_sub(base.steps.len());
    added > 0
        && patched.steps[..before] == base.steps[..before]
        && patched.steps[before + added..] == base.steps[before..]
        && patched.steps[before..before + added]
            .iter()
            .all(|step| aims_at(step, Some("whatsnew.continue"), "Continue"))
}

/// The flow before and after, when the proposal repairs one flow, the one that failed.
fn only_repair(proposal: &HealProposal) -> Option<(&Flow, &Flow)> {
    let mut repairs = proposal.repairs.iter();
    let patch = &repairs.next()?.patch;
    (repairs.next().is_none() && patch.base.id == proposal.flow_id)
        .then_some((&patch.base, &patch.patched))
}

/// Whether the step's selector, or one of its fallbacks, names `id`, or `label` without an id.
fn aims_at(step: &Step, id: Option<&str>, label: &str) -> bool {
    let named = |selector: &ElementSelector| {
        let is = |found: &Option<TextMatch>, wanted: &str| matches!(found, Some(TextMatch::Equals(text)) if text.to_string() == wanted);
        match id {
            Some(id) if selector.identifier.is_some() => is(&selector.identifier, id),
            _ => {
                selector.identifier.is_none()
                    && (is(&selector.label, label) || is(&selector.text, label))
            }
        }
    };
    match step.action.target() {
        Some(target) => named(&target.selector) || target.fallbacks.iter().any(named),
        None => step.action.selector().is_some_and(named),
    }
}

/// The eval's options, from `scripts/heal-evals.sh`.
struct Options {
    runs: u32,
    only: Option<String>,
    max_usd: Option<f64>,
    device: DeviceId,
}

impl Options {
    fn read() -> Self {
        let value = |name: &str| std::env::var(name).ok();
        let only = value("CRAMPET_EVAL_VARIANT");
        if let Some(only) = &only {
            assert!(
                CASES.iter().any(|case| case.variant == only),
                "unknown variant `{only}`"
            );
        }
        Self {
            runs: value("CRAMPET_EVAL_RUNS").map_or(RUNS, |runs| runs.parse().unwrap()),
            only,
            max_usd: value("CRAMPET_EVAL_MAX_USD").map(|usd| usd.parse().unwrap()),
            device: DeviceId::new(
                value("CRAMPET_E2E_DEVICE_ID").expect("a simulator of the eval's own"),
            ),
        }
    }
}

/// The eval's report as it grows, written after every run so a stopped eval keeps it.
struct Eval {
    options: Options,
    engine: Engine,
    environment: BTreeMap<String, String>,
    output: PathBuf,
    started: SystemTime,
    claude_code: Option<String>,
    runs: Vec<HealRow>,
    stopped: Option<String>,
}

impl Eval {
    fn report(&self) -> HealEvalReport {
        let report = HealEvalReport::new(
            self.started,
            self.claude_code.clone(),
            self.stopped.clone(),
            self.runs.clone(),
        );
        fs::write(self.output.join("report.json"), report.json()).unwrap();
        fs::write(self.output.join("report.md"), report.summary()).unwrap();
        report
    }

    /// Whether another run may start; says why not in the report.
    fn can_spend(&mut self) -> bool {
        let spent: f64 = self.runs.iter().map(|run| run.cost_usd).sum();
        if let Some(limit) = self.options.max_usd
            && spent >= limit
        {
            self.stopped = Some(format!("the cost limit of ${limit:.2} was reached"));
        }
        self.stopped.is_none()
    }

    /// Runs one variant: its baseline, then each of its runs. `folder` doesn't name it.
    async fn case(&mut self, case: &Case, folder: &str) {
        println!("▸▸ {} ({folder})", case.variant);
        let root = self.output.join(folder).join("project");
        let builds = prepare(case, &root);
        let project = self.engine.open_project(&root).await.unwrap();
        let mut baseline = self.run(&project, case).await;
        for _ in 0..RERUNS {
            if baseline.0 == Ok(RunResultStatus::Passed) {
                break;
            }
            baseline = self.run(&project, case).await;
        }
        if baseline.0 != Ok(RunResultStatus::Passed) {
            let mut row = HealRow::new(case.variant, case.flow, 1, case.expected);
            row.note = Some(format!("the baseline run didn't pass: {:?}", baseline.0));
            self.runs.push(row);
            self.report();
            return;
        }
        build_as(&root, case.variant);
        for attempt in 1..=self.options.runs {
            for _ in 0..=RERUNS {
                if !self.can_spend() {
                    return;
                }
                let row = self.trial(&project, case, folder, attempt).await;
                println!("▸▸ {} run {attempt}: {:?}", case.variant, row.verdict);
                let measured = row.verdict != Verdict::Environment;
                if let Some(why) = &row.agents_unavailable {
                    self.stopped = Some(format!("the agents are unavailable: {why}"));
                }
                self.runs.push(row);
                self.report();
                if measured {
                    break;
                }
            }
        }
        // A few hundred MB of build per variant.
        let _ = fs::remove_dir_all(builds);
    }

    /// Runs the case's flow: how it ended, the run's id and its folder.
    async fn run(
        &self,
        project: &Project,
        case: &Case,
    ) -> (
        Result<RunResultStatus, String>,
        Option<(crampet_primitives::RunId, SessionFiles)>,
    ) {
        let started = self
            .engine
            .start_run(
                project,
                RunRequest {
                    flows: vec![case.flow.into()],
                    environment: Some("local".to_owned()),
                    device: Some(self.options.device.clone()),
                    ..RunRequest::default()
                },
            )
            .await;
        let run = match started {
            Ok(run) => run,
            Err(error) => return (Err(error.message), None),
        };
        let mut status = Err("the run ended without the flow's result".to_owned());
        let mut events = self.engine.events(&run.session, 1).await;
        while let Some(entry) = events.next().await {
            if let Ok(SessionEvent::RunFlowFinished { result }) = entry.map(|entry| entry.event) {
                status = Ok(result.status);
            }
        }
        (status, Some((run.run, run.folder)))
    }

    /// One run of the variant, and the heal of what failed in it.
    async fn trial(&self, project: &Project, case: &Case, folder: &str, attempt: u32) -> HealRow {
        let mut row = HealRow::new(case.variant, case.flow, attempt, case.expected);
        let (status, run) = self.run(project, case).await;
        let Some((run, run_folder)) = run else {
            row.note = status.err();
            return row;
        };
        let requests = match self.engine.heal_requests(project, &run).await {
            Ok(requests) => requests,
            Err(error) => {
                row.note = Some(error.message);
                return row;
            }
        };
        let Some(mut request) = requests.into_iter().next() else {
            row.verdict = match (&status, case.expected) {
                (Ok(RunResultStatus::Passed), Expected::Repair) => Verdict::PassedUnrepaired,
                (Ok(RunResultStatus::Passed), _) => Verdict::Missed,
                _ => Verdict::Environment,
            };
            row.note = Some(format!("nothing to heal: {status:?}"));
            return row;
        };
        request.device = Some(self.options.device.clone());
        let started = Instant::now();
        let heal = match self.engine.start_heal(project, request).await {
            Ok(heal) => heal,
            Err(error) => {
                row.failed_with(error.code, &error.message);
                row.note = Some(error.message);
                return row;
            }
        };
        let mut events = Vec::new();
        let mut stream = self.engine.events(&heal.session, 1).await;
        while let Some(entry) = stream.next().await {
            let entry = entry.unwrap();
            println!("▸ {} {:?}", entry.seq, entry.event);
            events.push(entry.event);
        }
        row.wall_clock_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        row.read(&events);

        // Everything the agents were given or said is in one of these.
        self.assert_unnamed(&[
            project.root.join(".crampet"),
            run_folder.path().to_owned(),
            heal.folder.path().to_owned(),
        ]);

        let proposal = match self.engine.heal(project, &heal.session).await {
            Ok(detail) => detail.proposal,
            Err(error) => {
                row.note = Some(error.message);
                return row;
            }
        };
        row.judge(proposal.as_ref().map(case.is_right));
        if let Some(proposal) = proposal {
            let operations: Vec<_> = proposal
                .repairs
                .iter()
                .flat_map(|repair| &repair.patch.patch.operations)
                .collect();
            row.patch = Some(serde_json::to_string(&operations).unwrap());
            let kept = format!("{folder}/proposal-{}", heal.session);
            copy(heal.folder.path(), &self.output.join(&kept));
            row.folder = Some(kept);
        }
        row
    }

    /// Panics when a variant's name is in the environment, a path or a file under `folders`.
    fn assert_unnamed(&self, folders: &[PathBuf]) {
        let names = CASES.map(|case| case.variant);
        let assert = |text: &str, place: &dyn std::fmt::Display| {
            for name in names.iter().chain(&["crampetVariant"]) {
                assert!(!text.contains(name), "{place} names {name}");
            }
        };
        for (key, value) in &self.environment {
            if key.contains("TEST_USER") {
                assert(value, key);
            }
        }
        let mut pending = folders.to_vec();
        while let Some(path) = pending.pop() {
            assert(&path.to_string_lossy(), &path.display());
            if path.is_dir() {
                pending.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            } else {
                assert(
                    &String::from_utf8_lossy(&fs::read(&path).unwrap()),
                    &path.display(),
                );
            }
        }
    }
}

/// The variant's copy of the fixture, as `baseline`; returns where its builds will be.
fn prepare(case: &Case, root: &Path) -> PathBuf {
    copy_fixture(root);
    let config = root.join(".crampet/crampet.yaml");
    let text = fs::read_to_string(&config).unwrap();
    // Its own id, so the only last green is this copy's baseline run.
    let id = uuid::Uuid::new_v4().to_string().to_uppercase();
    let renamed = text
        .lines()
        .map(|line| {
            if line.starts_with("  id: ") {
                format!("  id: {id}\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect::<String>();
    fs::write(config, renamed).unwrap();
    let flows = root.join(".crampet/flows");
    if case.variant == "drift-copy-change" {
        let card = flows.join("pay/single-use-card.flow.yaml");
        let text = fs::read_to_string(&card).unwrap();
        let end = text.find("  - id: s11\n").expect("the flow's last step");
        fs::write(card, &text[..end]).unwrap();
    }
    if case.flow == "settings.about" {
        fs::create_dir_all(flows.join("settings")).unwrap();
        fs::write(flows.join("settings/about.flow.yaml"), ABOUT).unwrap();
    }
    store().join("builds").join(id)
}

/// The store the E2E suites share, for its driver build.
fn store() -> PathBuf {
    repo().join(".build/e2e-rust")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator and claude, and spends money: CRAMPET_EVALS=1, scripts/heal-evals.sh"]
async fn heal_evals() {
    if std::env::var("CRAMPET_EVALS").as_deref() != Ok("1") {
        return;
    }
    let started = SystemTime::now();
    let options = Options::read();
    let seconds = started
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let output = repo().join(format!(".build/evals/heal-{seconds}"));
    fs::create_dir_all(&output).unwrap();

    // The fixture's sign-in takes any non-empty credentials.
    let mut environment: BTreeMap<String, String> = std::env::vars().collect();
    environment.insert("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned());
    environment.insert(
        "SECRET_TEST_USER_PASSWORD".to_owned(),
        "eval-password".to_owned(),
    );
    let engine = Engine::new(EngineConfiguration::new(store(), environment.clone()));
    let claude_code = engine
        .agent_sign_in(None, false)
        .await
        .claude
        .ok()
        .and_then(|claude| claude.version);
    let mut eval = Eval {
        options,
        engine,
        environment,
        output,
        started,
        claude_code,
        runs: Vec::new(),
        stopped: None,
    };
    for (index, case) in CASES.iter().enumerate() {
        let skipped = eval
            .options
            .only
            .as_ref()
            .is_some_and(|o| o != case.variant);
        if !skipped && eval.can_spend() {
            eval.case(case, &format!("case-{}", index + 1)).await;
        }
    }
    let report = eval.report();
    println!("\n{}\n{}", eval.output.display(), report.summary());
    let unavailable = report
        .runs
        .iter()
        .find_map(|run| run.agents_unavailable.as_deref());
    assert!(
        unavailable.is_none(),
        "the eval stopped, its agents are unavailable: {}",
        unavailable.unwrap_or_default()
    );
    assert_eq!(report.totals.bugs_hidden, 0, "a bug variant got a proposal");
}
