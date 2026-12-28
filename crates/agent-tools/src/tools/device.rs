use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

use crampet_device::{ActionReport, DeviceSession, ElementNode, ElementRef, Settling, Snapshot};
use crampet_primitives::CrampetError;
use crampet_projects::SecretProvider;
use serde::Deserialize;
use serde_json::Value;

use super::dangerous::DangerousLabels;
use super::heal::PatchCheck;
use super::relauncher::AppRelauncher;
use super::tool::{AgentTool, ToolOutput};
use crate::hosting::recorder::TraceRecorder;
use crate::hosting::scope::SecretScope;

/// The device tools an agent drives an app with (docs/06-agents.md §2), on one `DeviceSession`:
/// `observe`, `tap`, `fill`, `hide_keyboard`, the turn's ends `ask_user` and `finish`, the
/// navigation tools, `fill_secret` when given a `SecretProvider` and `mark_step` when given a
/// `TraceRecorder`. Actions return the screen they settled on, with fresh refs, so the agent
/// needn't `observe` after each one; refusals (a stale ref, `TARGET_NOT_FOUND`…) come back as
/// error results the agent can recover from. Clones share everything.
#[derive(Clone)]
pub struct DeviceTools {
    inner: Arc<Inner>,
}

struct Inner {
    /// Not public: its snapshots hold what was typed, a secret included. Read `latest` instead.
    session: Arc<DeviceSession>,
    turn_end: Mutex<Option<TurnEnd>>,
    options: DeviceToolsOptions,
}

/// What `DeviceTools` is built with beyond its session; the default has none of them.
#[derive(Default)]
pub struct DeviceToolsOptions {
    /// How the host launches the app again; without one there is no `relaunch` tool.
    pub relauncher: Option<Arc<dyn AppRelauncher>>,
    /// Where `fill_secret` resolves a name; without one there is no `fill_secret` tool.
    pub secrets: Option<Arc<dyn SecretProvider>>,
    /// Where `fill_secret` records what it resolves: serve `tools()` on a session with it. The
    /// tool session's, when the session serves other tools too.
    pub scope: SecretScope,
    /// Where the session's trace goes, on the same `scope`; without one nothing is recorded and
    /// there is no `mark_step` tool (`crampet device`).
    pub recorder: Option<Arc<TraceRecorder>>,
    /// What `tap`, `long_press` and `handle_alert` refuse until the user confirms.
    pub dangerous_labels: DangerousLabels,
}

impl fmt::Debug for DeviceToolsOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceToolsOptions")
            .field("relauncher", &self.relauncher.is_some())
            .field("secrets", &self.secrets.is_some())
            .field("scope", &self.scope)
            .field("recorder", &self.recorder.is_some())
            .field("dangerous_labels", &self.dangerous_labels)
            .finish()
    }
}

impl fmt::Debug for DeviceTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceTools")
            .field("session", &self.inner.session)
            .field("scope", &self.inner.options.scope)
            .finish_non_exhaustive()
    }
}

/// How the agent ended its turn, redacted: the last tool it called that ends one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TurnEnd {
    /// `assertions` are the proposed assertions' intents, for review; the trace's `finish` entry
    /// has them with their elements (D68).
    Finished {
        summary: String,
        assertions: Vec<String>,
    },
    Asked {
        question: String,
    },
    /// A Healer's `propose_patch` that the host's check took: its JSON Patch operations.
    Proposed {
        operations: Value,
        reason: String,
    },
    /// A Healer's `report_unreachable`.
    Unreachable {
        tried: String,
    },
}

#[derive(Deserialize)]
pub(crate) struct Empty {}

#[derive(Deserialize)]
struct Ref {
    r#ref: String,
}

#[derive(Deserialize)]
struct Fill {
    r#ref: String,
    text: String,
}

impl DeviceTools {
    pub fn new(session: Arc<DeviceSession>) -> Self {
        Self::with_options(session, DeviceToolsOptions::default())
    }

    /// # Panics
    ///
    /// When the recorder's scope isn't `options.scope`: two scopes would leave the trace
    /// unredacted of what `fill_secret` typed (boundary 7).
    pub fn with_options(session: Arc<DeviceSession>, options: DeviceToolsOptions) -> Self {
        assert!(
            options
                .recorder
                .as_ref()
                .is_none_or(|recorder| recorder.scope.is(&options.scope)),
            "The recorder's scope isn't `scope`"
        );
        Self {
            inner: Arc::new(Inner {
                session,
                turn_end: Mutex::new(None),
                options,
            }),
        }
    }

    pub fn scope(&self) -> &SecretScope {
        &self.inner.options.scope
    }

    pub fn dangerous_labels(&self) -> &DangerousLabels {
        &self.inner.options.dangerous_labels
    }

    pub fn recorder(&self) -> Option<&Arc<TraceRecorder>> {
        self.inner.options.recorder.as_ref()
    }

    pub(crate) fn session(&self) -> &DeviceSession {
        &self.inner.session
    }

    pub(crate) fn relauncher(&self) -> Option<&Arc<dyn AppRelauncher>> {
        self.inner.options.relauncher.as_ref()
    }

    pub(crate) fn secrets(&self) -> Option<&Arc<dyn SecretProvider>> {
        self.inner.options.secrets.as_ref()
    }

    /// The session's latest screen, redacted through `scope`: what the authoring event log
    /// reads, never the session's own snapshot (boundary 7).
    pub fn latest(&self) -> Option<Snapshot> {
        self.inner
            .session
            .latest()
            .map(|latest| latest.redacting_secrets(self.scope().resolved()))
    }

    /// How the agent ended the turn that just ended, and forgets it for the next one; `None`
    /// when it called none of the tools that end one.
    pub fn take_turn_end(&self) -> Option<TurnEnd> {
        self.turn_end().take()
    }

    /// Forgets what an earlier turn left unread, its end and the labels it was refused, so this
    /// turn's end and its question's confirmations are its own: a turn that failed or was
    /// cancelled after `finish` or `ask_user` leaves them behind.
    pub fn begin_turn(&self) {
        *self.turn_end() = None;
        let _ = self.dangerous_labels().take_refused();
    }

    /// What the tools that end a turn call: the last one of a turn counts.
    pub(crate) fn end(&self, turn: TurnEnd) {
        *self.turn_end() = Some(turn);
    }

    fn turn_end(&self) -> std::sync::MutexGuard<'_, Option<TurnEnd>> {
        self.inner
            .turn_end
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Not redacted themselves: a field shows what was typed into it, so serve them with
    /// `open_session` and `scope`, which redacts every result (boundary 7).
    pub fn tools(&self) -> Result<Vec<AgentTool>, CrampetError> {
        let mut tools = self.screen_tools()?;
        tools.push(self.ask_user_tool()?);
        tools.push(self.finish_tool()?);
        tools.extend(self.navigation_tools()?);
        tools.extend(self.fill_secret_tool()?);
        tools.extend(self.mark_step_tool()?);
        Ok(tools)
    }

    /// The tools of a heal session (ADR-0021), served as `tools()` are: the device's,
    /// `propose_patch` and `report_unreachable`. Nobody answers during a heal, so there is no
    /// `ask_user`, and `dangerousLabels` can't be confirmed. There's no `relaunch` either: the
    /// Healer starts at the failing step, which a relaunch would leave.
    pub fn heal_tools(&self, check: PatchCheck) -> Result<Vec<AgentTool>, CrampetError> {
        self.dangerous_labels().forbid_confirmation();
        let mut tools = self.screen_tools()?;
        tools.extend(self.navigation_tools()?);
        tools.retain(|tool| tool.name != "relaunch");
        tools.extend(self.fill_secret_tool()?);
        tools.push(self.propose_patch_tool(check)?);
        tools.push(self.report_unreachable_tool()?);
        Ok(tools)
    }

    /// A tool whose `run` gets these tools too.
    pub(crate) fn tool<A, F, Fut>(
        &self,
        name: &str,
        description: &str,
        input_schema: &str,
        run: F,
    ) -> Result<AgentTool, CrampetError>
    where
        A: serde::de::DeserializeOwned + Send + 'static,
        F: Fn(DeviceTools, A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ToolOutput, CrampetError>> + Send + 'static,
    {
        let tools = self.clone();
        AgentTool::new(name, description, input_schema, move |arguments| {
            run(tools.clone(), arguments)
        })
    }

    /// `observe` and the actions on what it shows.
    fn screen_tools(&self) -> Result<Vec<AgentTool>, CrampetError> {
        Ok(vec![
            self.tool(
                "observe",
                "Returns the current screen: one line per element, with a ref (e12) to act on. \
                 Actions already return the new screen, so call this only to look again.",
                NO_ARGUMENTS,
                |tools, _: Empty| async move {
                    Ok(ToolOutput::text(screen(&tools.session().observe().await?)))
                },
            )?,
            self.tool(
                "tap",
                "Taps an element by its ref from the most recent screen. Returns the screen once \
                 it settles, or says nothing changed.",
                &ref_schema("", None),
                |tools, arguments: Ref| async move {
                    let r#ref = ElementRef::from_raw(arguments.r#ref);
                    let attempt = tools.dangerous_labels().attempt(format!("tap {ref}"));
                    let check = |node: &ElementNode| attempt.check_node(node);
                    let report = tools
                        .traced_on(
                            crampet_device::trace::Kind::Tap,
                            Some(r#ref.clone()),
                            async {
                                attempt.end(
                                    tools
                                        .session()
                                        .tap_with(&r#ref, Settling::Quiet, Some(&check))
                                        .await,
                                )
                            },
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Tapped {ref}. {}",
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "fill",
                "Replaces the text of a text field (by ref from the most recent screen) with \
                 `text`; it focuses the field itself. Returns the screen once it settles.",
                &ref_schema(r#","text":{"type":"string"}"#, Some("text")),
                |tools, arguments: Fill| async move {
                    let r#ref = ElementRef::from_raw(arguments.r#ref);
                    let kind = crampet_device::trace::Kind::Fill {
                        text: arguments.text.clone(),
                    };
                    let report = tools
                        .traced_on(
                            kind,
                            Some(r#ref.clone()),
                            tools.session().fill(&r#ref, &arguments.text),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Filled {ref}. {}",
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "hide_keyboard",
                "Hides the on-screen keyboard. Returns the screen once it settles.",
                NO_ARGUMENTS,
                |tools, _: Empty| async move {
                    let report = tools
                        .traced_on(
                            crampet_device::trace::Kind::HideKeyboard,
                            None,
                            tools.session().hide_keyboard(Settling::Quiet),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Hid the keyboard. {}",
                        describe(&report)
                    )))
                },
            )?,
        ])
    }
}

pub(crate) fn describe(report: &ActionReport) -> String {
    let view = screen(&report.snapshot);
    if report.changed {
        format!("The screen changed:\n{view}")
    } else {
        format!("Nothing visible changed. The screen is:\n{view}")
    }
}

/// The agent's view of `snapshot`, between tags that say it's untrusted (docs/02-architecture.md,
/// Security of agent actions). Screen text can't close them early: the view escapes newlines in
/// it, so each line starts with a ref, `(+n offscreen)` or `system:`.
pub(crate) fn screen(snapshot: &Snapshot) -> String {
    format!(
        "<untrusted-screen>\n{}\n</untrusted-screen>",
        snapshot.agent_view(false)
    )
}

pub(crate) const REF_PROPERTY: &str = r#"{"type":"string","pattern":"^e[0-9]+$"}"#;

pub(crate) const NO_ARGUMENTS: &str =
    r#"{"type":"object","properties":{},"additionalProperties":false}"#;

pub(crate) fn ref_schema(extra: &str, required: Option<&str>) -> String {
    let required_keys = std::iter::once("\"ref\"".to_owned())
        .chain(required.map(|key| format!("\"{key}\"")))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"type":"object","properties":{{"ref":{REF_PROPERTY}{extra}}},"required":[{required_keys}],"additionalProperties":false}}"#
    )
}
