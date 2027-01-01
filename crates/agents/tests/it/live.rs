//! Real turns through `claude -p` on this machine's login (`~/.claude`): a Planner turn on Haiku,
//! to see its cost and turn shape, and two Triage turns on the role's default model over hand-made
//! screens of the fixture app. A few cents in all: run it by hand
//! with `CRAMPET_LIVE_CLAUDE=1 cargo nextest run -p crampet-agents live:: --run-ignored all`.
//! `CRAMPET_LIVE_TRANSCRIPT=<file>` also writes the raw stream-json lines there.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_agents::claude_code::{Authentication, ClaudeCodeCli, Configuration, Turn};
use crampet_agents::{
    AgentBackend, ClaudeCodeEvent, ClaudeCodeResult, ClaudeModel, EventHandler, PlannerAgent,
    TriagerAgent,
};
use crampet_authoring::{PlanRequest, Planner};
use crampet_device::{ElementNode, Snapshot};
use crampet_flows::Flow;
use crampet_healing::{FailureClass, TriageRequest, Triager};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Rect, Role, SecretRedaction, Size};
use crampet_processes::{
    Lines, ProcessCommand, ProcessOutput, ProcessRunner, ProcessRunning, RunningProcess,
    StreamingProcess,
};
use tokio::sync::mpsc;

/// The real runner, keeping a copy of each streamed line.
#[derive(Debug, Clone, Default)]
struct Teeing {
    runner: ProcessRunner,
    lines: Arc<Mutex<Vec<String>>>,
}

#[derive(Debug)]
struct TeedProcess {
    inner: Box<dyn StreamingProcess>,
    lines: Mutex<Option<Lines>>,
}

#[async_trait]
impl RunningProcess for TeedProcess {
    fn pid(&self) -> u32 {
        self.inner.pid()
    }
    fn is_running(&self) -> bool {
        self.inner.is_running()
    }
    fn interrupt(&self) {
        self.inner.interrupt();
    }
    fn terminate(&self) {
        self.inner.terminate();
    }
    fn kill(&self) {
        self.inner.kill();
    }
    async fn wait_for_exit(&self) -> i32 {
        self.inner.wait_for_exit().await
    }
}

impl StreamingProcess for TeedProcess {
    fn take_lines(&self) -> Option<Lines> {
        self.lines.lock().unwrap().take()
    }
}

#[async_trait]
impl ProcessRunning for Teeing {
    async fn run(
        &self,
        command: &ProcessCommand,
        timeout: Option<Duration>,
        check: bool,
    ) -> Result<ProcessOutput, CrampetError> {
        self.runner.run(command, timeout, check).await
    }

    fn start(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn RunningProcess>, CrampetError> {
        self.runner.start(command, output, redaction)
    }

    fn start_streaming(
        &self,
        command: &ProcessCommand,
        error_output: Option<&Path>,
    ) -> Result<Box<dyn StreamingProcess>, CrampetError> {
        let inner = self.runner.start_streaming(command, error_output)?;
        let mut source = inner.take_lines().expect("fresh lines");
        let (sender, receiver) = mpsc::unbounded_channel();
        let kept = Arc::clone(&self.lines);
        tokio::spawn(async move {
            while let Some(line) = source.next().await {
                if let Ok(line) = &line {
                    kept.lock().unwrap().push(line.clone());
                }
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Box::new(TeedProcess {
            inner,
            lines: Mutex::new(Some(Lines::new(receiver))),
        }))
    }
}

/// The CLI, keeping each event.
#[derive(Debug)]
struct Recording {
    cli: ClaudeCodeCli,
    events: Arc<Mutex<Vec<ClaudeCodeEvent>>>,
}

#[async_trait]
impl AgentBackend for Recording {
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        let events = Arc::clone(&self.events);
        let handler: EventHandler = Arc::new(move |event| {
            events.lock().unwrap().push(event);
            Box::pin(async {})
        });
        self.cli.run(&turn, handler).await
    }
}

/// The CLI on this machine's login, or `None` when live tests aren't asked for.
fn live() -> Option<(Arc<Recording>, Teeing)> {
    if std::env::var("CRAMPET_LIVE_CLAUDE").as_deref() != Ok("1") {
        return None;
    }
    let environment = std::env::vars().collect();
    let configuration = Configuration::discover(
        &environment,
        None,
        None,
        std::collections::BTreeMap::default(),
        None,
    )
    .unwrap();
    assert_eq!(configuration.authentication, Authentication::ClaudeLogin);
    let runner = Teeing::default();
    let recording = Arc::new(Recording {
        cli: ClaudeCodeCli::with_runner(configuration, runner.clone(), environment),
        events: Arc::default(),
    });
    Some((recording, runner))
}

#[tokio::test]
#[ignore = "Runs a real `claude -p` turn: set CRAMPET_LIVE_CLAUDE=1"]
async fn a_planner_turn_through_claude_code() {
    // Given a Planner on this machine's login
    let Some((recording, runner)) = live() else {
        return;
    };
    let mut planner = PlannerAgent::new(
        Arc::clone(&recording) as Arc<dyn AgentBackend>,
        std::env::temp_dir().join("crampet-live-rust"),
    );
    planner.model = ClaudeModel::HAIKU;

    // When it plans one step
    let plan = planner
        .plan(PlanRequest::new("Open the Settings tab", Vec::new()))
        .await
        .unwrap();

    // Then the turn's events and the plan are printed for a person to compare
    for event in recording.events.lock().unwrap().iter() {
        match event {
            ClaudeCodeEvent::Started(session) => println!(
                "LIVE started model={:?} version={:?}",
                session.model, session.version
            ),
            ClaudeCodeEvent::Assistant(blocks) => {
                println!("LIVE assistant blocks={}", blocks.len());
            }
            ClaudeCodeEvent::ToolResults(results) => println!("LIVE toolResults {}", results.len()),
            ClaudeCodeEvent::Retrying { .. } => println!("LIVE retrying"),
            ClaudeCodeEvent::Finished(result) => println!(
                "LIVE finished cost={} turns={} subtype={:?} usage={:?} duration={:?}",
                result.cost_usd, result.turns, result.subtype, result.usage, result.duration
            ),
            ClaudeCodeEvent::Other(other) => {
                println!("LIVE other {}", other.chars().take(60).collect::<String>());
            }
        }
    }
    println!("LIVE plan {:?}", plan.intents);
    if let Ok(file) = std::env::var("CRAMPET_LIVE_TRANSCRIPT") {
        let lines = runner.lines.lock().unwrap().join("\n");
        std::fs::write(file, lines + "\n").unwrap();
    }
}

const CARD_FLOW: &str = r#"crampet: 0
id: pay.single-use-card
name: Generate a single-use card
intent: Generate a single-use card and see its masked number
steps:
  - id: s1
    intent: Generate a card
    tapOn:
      selector: { id: "suc.generate" }
  - id: s2
    intent: The card shows its masked number
    assertText:
      selector: { id: "suc.cardNumber" }
      equals: "•••• •••• •••• 4242"
    locked: true
"#;

/// The fixture's single-use card screen, with `elements` as `(role, id, label)`.
fn card_screen(elements: &[(Role, &str, &str)]) -> Snapshot {
    let frame = |y: f64, height: f64| Rect {
        x: 0.0,
        y,
        width: 402.0,
        height,
    };
    let mut root = ElementNode::new(
        "e1".into(),
        Role::Application,
        "Application",
        frame(0.0, 874.0),
    );
    let mut y = 100.0;
    for (index, (role, id, label)) in elements.iter().enumerate() {
        let r#ref = format!("e{}", index + 2).as_str().into();
        let mut node = ElementNode::new(r#ref, *role, role.as_str(), frame(y, 40.0));
        node.identifier = Some((*id).to_owned());
        node.label = Some((*label).to_owned());
        y += 60.0;
        root.children.push(node);
    }
    Snapshot {
        generation: 1,
        app_id: "dev.crampet.fixtures.sampleapp".to_owned(),
        root,
        system: Vec::new(),
        screen: Size {
            width: 402.0,
            height: 874.0,
        },
        taken_at: SystemTime::UNIX_EPOCH,
    }
}

fn card_failure(
    step: &str,
    error: CrampetError,
    screen: &[(Role, &str, &str)],
    last_green: &[(Role, &str, &str)],
) -> TriageRequest {
    let flow = Flow::parse(CARD_FLOW, None).unwrap();
    let intent = flow.step(step).unwrap().intent.clone();
    TriageRequest {
        flow,
        step: step.into(),
        intent,
        error,
        screen: Some(card_screen(screen)),
        last_green: Some(card_screen(last_green)),
    }
}

#[tokio::test]
#[ignore = "Runs two real `claude -p` turns: set CRAMPET_LIVE_CLAUDE=1"]
async fn triage_tells_a_renamed_id_from_a_wrong_card_number() {
    // Given a Triager, a renamed button and a wrong card number
    let Some((recording, _)) = live() else {
        return;
    };
    let triager = TriagerAgent::new(
        Arc::clone(&recording) as Arc<dyn AgentBackend>,
        std::env::temp_dir().join("crampet-live-rust"),
    );
    let generate = (Role::Button, "suc.generate", "Generate card");
    let number = |digits| (Role::StaticText, "suc.cardNumber", digits);
    let done = (Role::Button, "suc.done", "Done");

    // `drift-renamed-ids`: the button has another id and the same label.
    let renamed = card_failure(
        "s1",
        CrampetError::new(
            Code::SelectorNotFound,
            "Nothing matches id \"suc.generate\"",
        ),
        &[(Role::Button, "suc.create", "Generate card")],
        &[generate],
    );
    // `bug-wrong-number`.
    let wrong = card_failure(
        "s2",
        CrampetError::new(
            Code::AssertionFailed,
            "The text is \"•••• •••• •••• 0000\", not \"•••• •••• •••• 4242\"",
        ),
        &[number("•••• •••• •••• 0000"), done],
        &[number("•••• •••• •••• 4242"), done],
    );

    // When both are triaged
    let drift = triager.triage(renamed).await.unwrap();
    let regression = triager.triage(wrong).await.unwrap();

    for event in recording.events.lock().unwrap().iter() {
        if let ClaudeCodeEvent::Finished(result) = event {
            println!(
                "LIVE finished cost={} turns={}",
                result.cost_usd, result.turns
            );
        }
    }
    println!("LIVE {drift:?}\nLIVE {regression:?}");

    // Then the first is drift and the second a regression, both confidently
    assert_eq!(drift.class(), FailureClass::Drift);
    assert!(drift.is_confident());
    assert_eq!(regression.class(), FailureClass::Regression);
    assert!(regression.is_confident());
}
