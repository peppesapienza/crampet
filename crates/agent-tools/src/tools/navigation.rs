use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use crampet_device::trace::{AlertResponse, Kind, WaitState};
use crampet_device::{
    AlertAction, DeviceAlert, DeviceFrame, ElementNode, ElementRef, ScrollDirection, Snapshot,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;

use super::device::{DeviceTools, Empty, NO_ARGUMENTS, REF_PROPERTY, describe, ref_schema, screen};
use super::relauncher::AppRelauncher;
use super::tool::{AgentTool, ToolOutput};
use super::trace::Relaunched;

/// How long `handle_alert` waits for a prompt: one that a tap just caused can take a moment.
const ALERT_WAIT: Duration = Duration::from_secs(3);

/// How long `long_press` holds in milliseconds: `HOLD_MS` unless told otherwise, within
/// `HOLD_RANGE`.
const HOLD_MS: i64 = 1000;
const HOLD_RANGE: RangeInclusive<i64> = 300..=5000;

/// How long `wait_for` waits in milliseconds: `WAIT_MS` unless told otherwise, within
/// `WAIT_RANGE`.
const WAIT_MS: i64 = 5000;
const WAIT_RANGE: RangeInclusive<i64> = 0..=30_000;

/// How long `relaunch` waits for the app to be in the foreground again.
const RELAUNCH_WAIT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct LongPress {
    r#ref: String,
    duration_ms: Option<i64>,
}

#[derive(Deserialize)]
struct Gesture {
    direction: ScrollDirection,
    r#ref: Option<String>,
}

impl Gesture {
    fn element(&self) -> Option<ElementRef> {
        self.r#ref.clone().map(ElementRef::from_raw)
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum AlertAnswer {
    Accept,
    Dismiss,
    TapButton,
}

#[derive(Deserialize)]
struct Alert {
    action: AlertAnswer,
    label: Option<String>,
}

impl Alert {
    fn answer(&self) -> &'static str {
        match self.action {
            AlertAnswer::Accept => "accept",
            AlertAnswer::Dismiss => "dismiss",
            AlertAnswer::TapButton => "tap_button",
        }
    }

    /// Fails with `INVALID_ARGS` for `tap_button` without a `label`.
    fn device_action(&self) -> Result<AlertAction, CrampetError> {
        match (self.action, &self.label) {
            (AlertAnswer::Accept, _) => Ok(AlertAction::Accept),
            (AlertAnswer::Dismiss, _) => Ok(AlertAction::Dismiss),
            (AlertAnswer::TapButton, Some(label)) => Ok(AlertAction::TapButton(label.clone())),
            (AlertAnswer::TapButton, None) => Err(CrampetError::new(
                Code::InvalidArguments,
                "`tap_button` needs a `label`",
            )
            .with_hint("Pass the button's label exactly as the alert shows it")),
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum WaitStateArgument {
    Visible,
    Gone,
}

#[derive(Deserialize)]
struct WaitFor {
    text: Option<String>,
    r#ref: Option<String>,
    state: Option<WaitStateArgument>,
    timeout_ms: Option<i64>,
}

/// What `wait_for` waits for, and whether a screen shows it.
enum Subject {
    Text(String),
    Ref(ElementRef),
}

impl Subject {
    fn name(&self) -> String {
        match self {
            Subject::Text(text) => format!("\"{text}\""),
            Subject::Ref(r#ref) => r#ref.to_string(),
        }
    }

    fn is_shown(&self, screen: &Snapshot) -> bool {
        match self {
            Subject::Text(text) => screen.shows_text(text),
            Subject::Ref(r#ref) => screen.shows(r#ref),
        }
    }
}

impl WaitFor {
    /// Fails with `INVALID_ARGS` unless exactly one of `text` and `ref` is given.
    fn subject(&self) -> Result<Subject, CrampetError> {
        match (&self.text, &self.r#ref) {
            (Some(text), None) => Ok(Subject::Text(text.clone())),
            (None, Some(r#ref)) => Ok(Subject::Ref(ElementRef::from_raw(r#ref.clone()))),
            _ => Err(CrampetError::new(
                Code::InvalidArguments,
                "Pass exactly one of `text` and `ref`",
            )
            .with_hint("Use `text` to wait for something that isn't on the screen yet")),
        }
    }

    /// The element waited for on a screen: `ref`'s, else the first that shows `text`.
    fn target(&self, screen: &Snapshot) -> Option<ElementRef> {
        match (&self.r#ref, &self.text) {
            (Some(r#ref), _) => Some(ElementRef::from_raw(r#ref.clone())),
            (None, Some(text)) => screen.element_showing(text).map(|node| node.r#ref.clone()),
            (None, None) => None,
        }
    }
}

#[derive(Deserialize)]
struct Relaunch {
    clear_state: Option<bool>,
}

fn gesture_schema() -> String {
    format!(
        r#"{{"type":"object","properties":{{"direction":{{"type":"string","enum":["up","down","left","right"]}},"ref":{REF_PROPERTY}}},"required":["direction"],"additionalProperties":false}}"#
    )
}

fn response(action: &AlertAction) -> AlertResponse {
    match action {
        AlertAction::Accept => AlertResponse::Accept,
        AlertAction::Dismiss => AlertResponse::Dismiss,
        AlertAction::TapButton(label) => AlertResponse::Tap {
            button: label.clone(),
        },
    }
}

/// `milliseconds` as a duration. Fails with `INVALID_ARGS` outside `range`, which the schema
/// states too.
fn duration(milliseconds: i64, range: &RangeInclusive<i64>) -> Result<Duration, CrampetError> {
    if !range.contains(&milliseconds) {
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("{milliseconds} ms is out of range"),
        )
        .with_hint(format!("Use {} to {} ms", range.start(), range.end())));
    }
    Ok(Duration::from_millis(milliseconds.unsigned_abs()))
}

impl DeviceTools {
    /// The tools that move around the app and look at it beyond `observe`; `relaunch` only when
    /// the host can launch the app.
    #[expect(
        clippy::too_many_lines,
        reason = "one list, in the order the agent is offered the tools"
    )]
    pub(crate) fn navigation_tools(&self) -> Result<Vec<AgentTool>, CrampetError> {
        let mut tools = vec![
            self.tool(
                "screenshot",
                "Returns a picture of the screen, for what `observe` can't show (images, \
                 colours, layout). Costs far more than `observe`: look there first.",
                NO_ARGUMENTS,
                |tools, _: Empty| async move {
                    let frame = tools.screenshot(0.5).await?;
                    #[expect(clippy::cast_possible_truncation, reason = "a screen's pixels, far inside i64")]
                    let (width, height) = (frame.size.width as i64, frame.size.height as i64);
                    Ok(
                        ToolOutput::text(format!("Screenshot, {width}×{height} pixels."))
                            .with_image(frame.jpeg, "image/jpeg"),
                    )
                },
            )?,
            self.tool(
                "long_press",
                &format!(
                    "Presses an element by its ref from the most recent screen and holds it \
                     (default {HOLD_MS} ms), e.g. to open a context menu. Returns the screen \
                     once it settles."
                ),
                &ref_schema(
                    &format!(
                        r#","duration_ms":{{"type":"integer","minimum":{},"maximum":{}}}"#,
                        HOLD_RANGE.start(),
                        HOLD_RANGE.end()
                    ),
                    None,
                ),
                |tools, arguments: LongPress| async move {
                    let r#ref = ElementRef::from_raw(arguments.r#ref);
                    let held = duration(arguments.duration_ms.unwrap_or(HOLD_MS), &HOLD_RANGE)?;
                    let attempt = tools
                        .dangerous_labels()
                        .attempt(format!("long-press {ref}"));
                    let check = |node: &ElementNode| attempt.check_node(node);
                    let report = tools
                        .traced_on(Kind::LongPress, Some(r#ref.clone()), async {
                            attempt.end(
                                tools
                                    .session()
                                    .long_press(&r#ref, held, Some(&check))
                                    .await,
                            )
                        })
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Long-pressed {ref}. {}",
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "scroll",
                "Scrolls so that content `direction` of what's shown comes into view: `down` \
                 reveals what's below. Scrolls the main scroll view, or the element `ref` if \
                 given. Returns the screen once it settles; \"nothing visible changed\" means \
                 the content ended.",
                &gesture_schema(),
                |tools, arguments: Gesture| async move {
                    let element = arguments.element();
                    let kind = Kind::Scroll {
                        direction: arguments.direction,
                    };
                    let report = tools
                        .traced_on(
                            kind,
                            element.clone(),
                            tools.session().scroll(arguments.direction, element.as_ref()),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Scrolled {}. {}",
                        arguments.direction.as_str(),
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "swipe",
                "Swipes in the direction the finger moves (`left` over a row reveals its \
                 actions; `down` over a sheet dismisses it), through the middle of the screen \
                 or of the element `ref`. To read further down a list use `scroll`. Returns the \
                 screen once it settles.",
                &gesture_schema(),
                |tools, arguments: Gesture| async move {
                    let element = arguments.element();
                    let kind = Kind::Swipe {
                        direction: arguments.direction,
                    };
                    let report = tools
                        .traced_on(
                            kind,
                            element.clone(),
                            tools.session().swipe(arguments.direction, element.as_ref()),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Swiped {}. {}",
                        arguments.direction.as_str(),
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "back",
                "Goes back one screen with the navigation bar's back button. Returns the screen \
                 once it settles. A screen without one (a sheet, the first screen) is an error: \
                 close it with its own button.",
                NO_ARGUMENTS,
                |tools, _: Empty| async move {
                    let report = tools
                        .traced(
                            |_| Kind::Back,
                            |screen| screen.back_button().map(|button| button.r#ref.clone()),
                            tools.session().back(),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!("Went back. {}", describe(&report))))
                },
            )?,
            self.tool(
                "handle_alert",
                "Answers the alert or system prompt showing (a permission request, \"Save \
                 Password?\"), waiting a few seconds for one. `accept` presses the agreeing \
                 button, `dismiss` the declining one, `tap_button` the one labelled `label`. An \
                 alert of the app itself is also in `observe`, with refs. Returns the screen \
                 once it settles.",
                r#"{"type":"object","properties":{"action":{"type":"string","enum":["accept","dismiss","tap_button"]},"label":{"type":"string","minLength":1}},"required":["action"],"additionalProperties":false}"#,
                |tools, arguments: Alert| async move {
                    let action = arguments.device_action()?;
                    let answer = arguments.answer();
                    let kind = Kind::HandleAlert {
                        response: response(&action),
                    };
                    let attempt = tools
                        .dangerous_labels()
                        .attempt(format!("answer the alert ({answer})"));
                    let check = |alert: &DeviceAlert| attempt.check_buttons(&alert.buttons);
                    let report = tools
                        .traced_on(kind, None, async {
                            let checks_prompt = attempt.check_answer(&action);
                            let answered = match checks_prompt {
                                Ok(checks_prompt) => {
                                    tools
                                        .session()
                                        .handle_alert(
                                            &action,
                                            ALERT_WAIT,
                                            checks_prompt.then_some(&check as _),
                                        )
                                        .await
                                }
                                Err(error) => Err(error),
                            };
                            attempt.end(answered)
                        })
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Answered the alert ({answer}). {}",
                        describe(&report)
                    )))
                },
            )?,
            self.tool(
                "wait_for",
                &format!(
                    "Waits until the on-screen `text` (a label or text exactly as `observe` \
                     shows it) or the element `ref` is `visible` (the default) or `gone`, for up \
                     to `timeout_ms` (default {WAIT_MS}). Returns the screen either way; says so \
                     when the wait timed out. `text` is the sturdier of the two for `gone`."
                ),
                &format!(
                    r#"{{"type":"object","properties":{{"text":{{"type":"string","minLength":1}},"ref":{REF_PROPERTY},"state":{{"type":"string","enum":["visible","gone"]}},"timeout_ms":{{"type":"integer","minimum":{},"maximum":{}}}}},"additionalProperties":false}}"#,
                    WAIT_RANGE.start(),
                    WAIT_RANGE.end()
                ),
                |tools, arguments: WaitFor| async move {
                    let timeout_ms = arguments.timeout_ms.unwrap_or(WAIT_MS);
                    let timeout = duration(timeout_ms, &WAIT_RANGE)?;
                    let subject = arguments.subject()?;
                    let gone = arguments.state == Some(WaitStateArgument::Gone);
                    let (now, other) = if gone {
                        ("gone", "visible")
                    } else {
                        ("visible", "not visible")
                    };
                    let state = if gone {
                        WaitState::Gone
                    } else {
                        WaitState::Visible
                    };
                    let text = arguments.text.clone();
                    let report = tools
                        .traced(
                            |waited| Kind::WaitFor {
                                state,
                                text,
                                waited,
                            },
                            |screen| arguments.target(screen),
                            tools
                                .session()
                                .wait_until(timeout, |screen| Ok(subject.is_shown(screen) != gone)),
                        )
                        .await?;
                    let name = subject.name();
                    let outcome = if report.held {
                        format!("{name} is {now}.")
                    } else {
                        format!("Timed out after {timeout_ms} ms: {name} is still {other}.")
                    };
                    Ok(ToolOutput::text(format!(
                        "{outcome} The screen is:\n{}",
                        screen(&report.snapshot)
                    )))
                },
            )?,
        ];
        if let Some(relauncher) = self.relauncher() {
            tools.push(self.relaunch_tool(relauncher.clone())?);
        }
        Ok(tools)
    }

    fn relaunch_tool(&self, relauncher: Arc<dyn AppRelauncher>) -> Result<AgentTool, CrampetError> {
        self.tool(
            "relaunch",
            "Quits the app and starts it again from its first screen. With `clear_state` it is \
             reinstalled first, so it forgets everything (login, settings, permissions). \
             Returns the screen it opens on.",
            r#"{"type":"object","properties":{"clear_state":{"type":"boolean"}},"additionalProperties":false}"#,
            move |tools, arguments: Relaunch| {
                let relauncher = relauncher.clone();
                async move {
                    let clear_state = arguments.clear_state.unwrap_or(false);
                    tools
                        .traced_on(Kind::Relaunch { clear_state }, None, async {
                            relauncher.relaunch(clear_state).await?;
                            tools.session().wait_until_foreground(RELAUNCH_WAIT).await?;
                            Ok(Relaunched)
                        })
                        .await?;
                    let opened = screen(&tools.session().observe().await?);
                    Ok(ToolOutput::text(format!(
                        "Relaunched{}. The screen is:\n{opened}",
                        if clear_state { " with a clean state" } else { "" }
                    )))
                }
            },
        )
    }

    /// How every tool here takes a picture. An image can't be redacted (boundary 7), so it's
    /// refused while the screen's tree shows a resolved secret (a masked field shows bullets).
    /// The scope is read in the device's turn, so a secret typed by a call queued before this
    /// one counts. Fails with `UNSUPPORTED` naming the secrets on screen.
    pub(crate) async fn screenshot(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        let scope = self.scope().clone();
        let check = move |snapshot: &Snapshot| {
            let shown = snapshot.secrets_shown(scope.resolved());
            if shown.is_empty() {
                return Ok(());
            }
            let names: Vec<String> = shown
                .iter()
                .map(|name| format!("${{secrets.{name}}}"))
                .collect();
            Err(CrampetError::new(
                Code::Unsupported,
                format!(
                    "{} is on the screen, and a picture can't hide it",
                    names.join(", ")
                ),
            )
            .with_hint("Use `observe`, which shows it redacted, or clear the field first"))
        };
        self.session().screenshot(scale, Some(&check)).await
    }
}
