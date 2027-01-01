use crate::support;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crampet_cli::authoring_report::{AuthoringPrompter, AuthoringPrompts, AuthoringReport, follow};
use crampet_cli::commands::{AuthorCommand, folder};
use crampet_cli::help::UsageError;
use crampet_cli::report::EntrySource;
use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::session_event::{
    AuthoringState, FlowRecord, FlowText, PlanQuestion, PlanRecord, TraceAction, TraceOutcome,
};
use crampet_engine::session_event::{SessionEntry, SessionEvent};
use crampet_engine::{AuthoringReply, AuthoringRequest};

use crampet_execution::{RunResultStatus, StepPath};
use crampet_flows::StepId;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword};
use crampet_projects::config::AgentRole;

fn parse(args: &[&str]) -> Result<AuthorCommand, UsageError> {
    let (spec, parsed) = support::parsed("crampet author", args)?;
    AuthorCommand::new(spec, &parsed)
}

// Options

#[test]
fn the_intent_alone_is_a_default_request() {
    // When only an intent is given
    let command = parse(&["Open the settings"]).unwrap();

    // Then everything else is the default
    assert_eq!(
        command.request(),
        AuthoringRequest::new("Open the settings")
    );
    assert_eq!(
        command,
        AuthorCommand {
            intent: "Open the settings".to_owned(),
            env: None,
            locale: None,
            device: None,
            launch_arguments: Vec::new(),
            flow_id: None,
            model: Vec::new(),
            project: folder("."),
        }
    );
}

#[test]
fn every_author_option_maps_to_the_request() {
    // When every option is given, one model for all and one for a role
    let command = parse(&[
        "Sign in",
        "--env",
        "local",
        "--locale",
        "de-DE",
        "--device-id",
        "434520FE",
        "--launch-arg",
        "-crampetTestMode",
        "--flow-id",
        "auth.sign-in-2",
        "--model",
        "sonnet",
        "--model",
        "operator=haiku",
    ])
    .unwrap();

    // Then each reaches the request
    assert_eq!(
        command.request(),
        AuthoringRequest {
            intent: "Sign in".to_owned(),
            environment: Some("local".to_owned()),
            device: Some(DeviceId::new("434520FE")),
            locale: DeviceLocale::new("de_DE"),
            launch_arguments: vec!["-crampetTestMode".to_owned()],
            flow_id: Some(FlowId::new("auth.sign-in-2")),
            models: BTreeMap::from([
                (AgentRole::Planner, "sonnet".to_owned()),
                (AgentRole::Operator, "haiku".to_owned()),
                (AgentRole::Synthesizer, "sonnet".to_owned()),
            ]),
        }
    );
}

#[test]
fn malformed_author_arguments_are_refused() {
    // Given no intent, an unknown role and an empty model
    for arguments in [
        &[][..],
        &["x", "--model", "healer=opus"],
        &["x", "--model", "operator="],
    ] {
        // When / Then each is refused
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}

// The prompts

/// A session's entries, as `Engine::events` would give them.
struct Entries(VecDeque<SessionEntry>);

impl EntrySource for Entries {
    fn next_entry(
        &mut self,
    ) -> impl Future<Output = Option<Result<SessionEntry, CrampetError>>> + Send {
        std::future::ready(self.0.pop_front().map(Ok))
    }
}

fn entry(seq: usize, event: SessionEvent) -> SessionEntry {
    SessionEntry {
        seq: seq as u64,
        at: SystemTime::now(),
        event,
    }
}

fn stream(events: Vec<SessionEvent>) -> Entries {
    Entries(
        events
            .into_iter()
            .enumerate()
            .map(|(index, event)| entry(index + 1, event))
            .collect(),
    )
}

/// What a test types, and what the prompter showed, sent and said.
#[derive(Default)]
struct Script {
    typed: VecDeque<String>,
    prompts: Vec<String>,
    replies: Vec<AuthoringReply>,
    said: Vec<String>,
    /// The replies refused before one is taken.
    refusals: usize,
    attempts: usize,
}

#[derive(Clone, Default)]
struct Scripted(Arc<Mutex<Script>>);

impl Scripted {
    fn typing(lines: &[&str]) -> Self {
        let scripted = Self::default();
        scripted.script().typed = lines.iter().map(|line| (*line).to_owned()).collect();
        scripted
    }

    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }
}

impl AuthoringPrompts for Scripted {
    fn line(&mut self, prompt: &str) -> impl Future<Output = Option<String>> + Send {
        let mut script = self.script();
        script.prompts.push(prompt.to_owned());
        std::future::ready(script.typed.pop_front())
    }

    fn reply(
        &mut self,
        reply: AuthoringReply,
    ) -> impl Future<Output = Result<(), CrampetError>> + Send {
        let mut script = self.script();
        script.attempts += 1;
        std::future::ready(if script.attempts <= script.refusals {
            Err(CrampetError::new(Code::InvalidArguments, "Not now"))
        } else {
            script.replies.push(reply);
            Ok(())
        })
    }

    fn say(&mut self, line: &str) {
        self.script().said.push(line.to_owned());
    }
}

fn plan(intents: &[&str]) -> PlanRecord {
    PlanRecord {
        intents: intents.iter().map(|intent| (*intent).to_owned()).collect(),
        reused_flows: Vec::new(),
        vars: Vec::new(),
        secrets: Vec::new(),
        questions: Vec::new(),
    }
}

fn state(state: AuthoringState) -> SessionEvent {
    SessionEvent::AuthoringStateChanged { state, error: None }
}

fn flow_text(id: &str, text: &str) -> FlowText {
    FlowText {
        id: FlowId::new(id),
        text: text.to_owned(),
    }
}

#[tokio::test]
async fn each_state_that_waits_is_asked_and_answered() {
    // Given a session that waits on the plan, a question, the recording and the save
    let plan = PlanRecord {
        reused_flows: vec![FlowId::new("auth.sign-in")],
        questions: vec![PlanQuestion {
            text: "Which account?".to_owned(),
            answer: None,
        }],
        ..plan(&["Tap Continue"])
    };
    let answered = plan.answering(&HashMap::from([(
        "Which account?".to_owned(),
        "The admin".to_owned(),
    )]));
    let events = waiting_session(plan, answered.clone());
    let scripted = Scripted::typing(&[
        "The admin",
        "",
        "y",
        "y",
        "Check the title too",
        "maybe",
        "y",
    ]);
    let mut prompter = AuthoringPrompter::new(scripted.clone());

    // When the prompter follows it
    let (report, failure) = follow(stream(events), &mut prompter, || async {
        panic!("Cancelled")
    })
    .await;

    // Then each prompt's answer is sent, an unclear one asked again, and the flow saved
    assert_eq!(failure, None);
    let script = scripted.script();
    assert_eq!(
        script.replies,
        vec![
            AuthoringReply::EditPlan(answered),
            AuthoringReply::ApprovePlan,
            AuthoringReply::allow_once(),
            AuthoringReply::RejectRecording {
                feedback: "Check the title too".to_owned()
            },
            AuthoringReply::Save,
        ]
    );
    assert_eq!(
        script.prompts.first().map(String::as_str),
        Some("Which account? ")
    );
    assert_eq!(script.said, vec!["error: Type y or n".to_owned()]);
    assert_eq!(report.state, Some(AuthoringState::Done));
    assert_eq!(report.exit_code(), 0);
    assert_eq!(
        report.saved.map(|(_, path)| path).as_deref(),
        Some("authored/x.flow.yaml")
    );
}

/// A session as the engine logs it, stopping at each state that waits for a reply.
fn waiting_session(plan: PlanRecord, answered: PlanRecord) -> Vec<SessionEvent> {
    vec![
        state(AuthoringState::Planning),
        SessionEvent::PlanProposed { plan },
        state(AuthoringState::AwaitingPlanReview),
        SessionEvent::PlanEdited { plan: answered },
        SessionEvent::QuestionAsked {
            question: "May I tap Delete?".to_owned(),
            confirms: vec!["Delete".to_owned()],
        },
        state(AuthoringState::NeedsInput),
        SessionEvent::TraceStepMarked {
            intent: "Tap Continue".to_owned(),
            assertions: Vec::new(),
        },
        SessionEvent::ExplorationFinished {
            summary: "Home shows".to_owned(),
            assertions: vec!["The greeting shows".to_owned()],
        },
        state(AuthoringState::AwaitingReview),
        SessionEvent::DraftReviewed {
            deterministic: flow_text("authored.x", "crampet: 0\nid: y"),
        },
        SessionEvent::DraftSynthesized {
            attempt: 1,
            flow: flow_text("authored.x", "crampet: 0\nid: x"),
        },
        state(AuthoringState::AwaitingSave),
        SessionEvent::FlowSaved {
            flow_id: FlowId::new("authored.x"),
            path: "authored/x.flow.yaml".to_owned(),
        },
        state(AuthoringState::Done),
    ]
}

#[tokio::test]
async fn quitting_or_the_end_of_input_cancels_the_session() {
    // Given a plan waiting, answered by `q` or by nothing
    for typed in [&["q"][..], &[]] {
        let events = vec![
            SessionEvent::PlanProposed {
                plan: plan(&["Tap Continue"]),
            },
            state(AuthoringState::AwaitingPlanReview),
            state(AuthoringState::Cancelled),
        ];

        // Given a prompter that types it
        let scripted = Scripted::typing(typed);
        let mut prompter = AuthoringPrompter::new(scripted.clone());
        let cancels = Mutex::new(0);

        // When it follows the session
        let (report, _) = follow(stream(events), &mut prompter, || async {
            *cancels.lock().unwrap() += 1;
        })
        .await;

        // Then it cancels once and replies nothing
        assert_eq!(*cancels.lock().unwrap(), 1, "{typed:?}");
        assert!(scripted.script().replies.is_empty(), "{typed:?}");
        assert_eq!(report.exit_code(), 1, "{typed:?}");
    }
}

#[tokio::test]
async fn a_refused_reply_is_reported_and_asked_again() {
    // Given a plan waiting and a first reply that's refused
    let events = vec![
        SessionEvent::PlanProposed {
            plan: plan(&["Tap Continue"]),
        },
        state(AuthoringState::AwaitingPlanReview),
    ];
    let scripted = Scripted::typing(&["y", "y"]);
    scripted.script().refusals = 1;
    let mut prompter = AuthoringPrompter::new(scripted.clone());

    // When the prompter follows
    let _ = follow(stream(events), &mut prompter, || async {}).await;

    // Then the refusal is said and the reply sent again
    let script = scripted.script();
    assert_eq!(script.attempts, 2);
    assert_eq!(script.said, vec!["error: Not now".to_owned()]);
}

// What it prints

fn printed(events: Vec<SessionEvent>) -> Vec<String> {
    let mut report = AuthoringReport::new();
    events
        .into_iter()
        .enumerate()
        .flat_map(|(index, event)| report.record(&entry(index + 1, event)))
        .collect()
}

fn verified(run: i64, runs: i64, result: FlowRecord) -> SessionEvent {
    SessionEvent::DraftVerified {
        attempt: 1,
        run,
        runs,
        result,
    }
}

fn record(status: RunResultStatus, duration_ms: i64) -> FlowRecord {
    FlowRecord {
        flow_id: FlowId::new("x"),
        status,
        duration_ms,
        stopped_at: None,
        error: None,
        app_state: None,
    }
}

#[test]
fn only_the_operator_s_model_prints() {
    // Given every role's start
    let started = |role: AgentRole| SessionEvent::AgentStarted {
        role: role.as_str().to_owned(),
        model: "claude-sonnet-5-5".to_owned(),
    };

    // When / Then only the operator's model is named
    assert_eq!(
        printed(vec![
            started(AgentRole::Planner),
            started(AgentRole::Operator),
            started(AgentRole::Synthesizer),
        ]),
        ["The operator runs on claude-sonnet-5-5."]
    );
}

#[test]
fn the_plan_the_recording_and_the_draft_print() {
    // When a plan, a walk and two verification runs are recorded
    let printed = printed(vec![
        SessionEvent::PlanProposed {
            plan: PlanRecord {
                reused_flows: vec![FlowId::new("auth.sign-in")],
                vars: vec!["EMAIL".to_owned()],
                questions: vec![PlanQuestion {
                    text: "Which user?".to_owned(),
                    answer: None,
                }],
                ..plan(&["Open Settings", "Sign out"])
            },
        },
        SessionEvent::TraceAction {
            action: TraceAction {
                tool: "tap".to_owned(),
                target: Some("#settings.tab".to_owned()),
                detail: None,
                outcome: TraceOutcome::Changed,
                message: None,
            },
        },
        SessionEvent::TraceAction {
            action: TraceAction {
                tool: "tap".to_owned(),
                target: Some("button “Delete”".to_owned()),
                detail: None,
                outcome: TraceOutcome::Failed,
                message: Some("CONFIRMATION_REQUIRED: no\nmore".to_owned()),
            },
        },
        SessionEvent::TraceStepMarked {
            intent: "Open Settings".to_owned(),
            assertions: Vec::new(),
        },
        SessionEvent::ExplorationFinished {
            summary: "Signed out".to_owned(),
            assertions: vec!["Welcome shows".to_owned()],
        },
        verified(1, 2, record(RunResultStatus::Passed, 900)),
        verified(
            2,
            2,
            FlowRecord {
                stopped_at: Some(StepPath::new(vec![StepId("s2".to_owned())])),
                error: Some(CrampetError::new(Code::TargetNotFound, "No Sign out")),
                ..record(RunResultStatus::Failed, 1200)
            },
        ),
    ]);

    // Then each prints, refusals cut to their first line
    assert_eq!(
        printed,
        [
            "",
            "Plan:",
            "  First runs: auth.sign-in",
            "  1. Open Settings",
            "  2. Sign out",
            "  Variables: EMAIL",
            "  Question: Which user? — (unanswered)",
            "    tap #settings.tab",
            "    tap button “Delete” — refused: CONFIRMATION_REQUIRED: no",
            "  ✓ Open Settings",
            "",
            "Recording: Signed out",
            "  Steps marked:",
            "    - Open Settings",
            "  Proposed checks:",
            "    - Welcome shows",
            "  Run 1 of 2 passed (0.9 s).",
            "  Run 2 of 2 failed at s2: No Sign out",
        ]
    );
}

#[test]
fn the_recording_lists_the_checks_steps_made_with_the_final_ones_once() {
    // When a step and the walk's end check the same label
    let printed = printed(vec![
        SessionEvent::TraceStepMarked {
            intent: "Open About".to_owned(),
            assertions: vec!["Label says Tapped".to_owned()],
        },
        SessionEvent::ExplorationFinished {
            summary: "Done".to_owned(),
            assertions: vec!["Label says Tapped".to_owned(), "Settings shows".to_owned()],
        },
    ]);

    // Then it's listed once
    assert_eq!(
        printed,
        [
            "  ✓ Open About",
            "      checks: Label says Tapped",
            "",
            "Recording: Done",
            "  Steps marked:",
            "    - Open About",
            "  Proposed checks:",
            "    - Label says Tapped",
            "    - Settings shows",
        ]
    );
}

#[test]
fn the_last_clean_run_makes_the_draft_golden() {
    // When three runs out of three pass
    let printed = printed(
        (1..=3)
            .map(|run| verified(run, 3, record(RunResultStatus::Passed, 1000)))
            .collect(),
    );

    // Then the draft is called golden
    assert_eq!(
        printed,
        [
            "  Run 1 of 3 passed (1.0 s).",
            "  Run 2 of 3 passed (1.0 s).",
            "  Run 3 of 3 passed (1.0 s).",
            "Golden: the draft passed 3 runs in a row.",
        ]
    );
}

#[test]
fn the_synthesiser_pass_prints_as_a_diff_of_the_deterministic_draft() {
    // Given a deterministic draft
    let base = "crampet: 0\nid: x\nsteps:\n  - id: s1\n    intent: Tap e3\n";

    // When one pass changes it and another keeps it
    let printed = printed(vec![
        SessionEvent::DraftReviewed {
            deterministic: flow_text("x", base),
        },
        SessionEvent::DraftSynthesized {
            attempt: 1,
            flow: flow_text("x", &base.replace("Tap e3", "Tap Next")),
        },
        SessionEvent::DraftReviewed {
            deterministic: flow_text("x", base),
        },
        SessionEvent::DraftSynthesized {
            attempt: 1,
            flow: flow_text("x", base),
        },
    ]);

    // Then a diff prints, then that it was kept
    assert_eq!(
        printed,
        [
            "",
            "The Synthesiser pass changed the draft:",
            "  --- a/x.flow.yaml",
            "  +++ b/x.flow.yaml",
            "  @@ -2,4 +2,4 @@",
            "   id: x",
            "   steps:",
            "     - id: s1",
            "  -    intent: Tap e3",
            "  +    intent: Tap Next",
            "The Synthesiser pass kept the draft as it was.",
        ]
    );
}
