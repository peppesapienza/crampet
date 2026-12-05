//! What each step does.

use std::collections::HashMap;
use std::time::Duration;

use crampet_device::{AlertAction, Settling};
use crampet_flows::{
    Action, AlertResponse, AssertText, ElementSelector, Mode, RunFlow, Target, WaitState,
};
use crampet_primitives::error::Code;
use crampet_primitives::wire::swift_duration;
use crampet_primitives::{CrampetError, Point, Size};

use super::{FlowExecution, Missing, StepContext, Stop};
use crate::matcher::{Match, SelectorMatcher};
use crate::result::StepWarning;

impl FlowExecution<'_> {
    /// Does what `action` says. Returns where a called flow stopped, if it did.
    pub(super) async fn perform(
        &mut self,
        action: &Action,
        context: &StepContext<'_>,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<Option<Stop>, CrampetError> {
        let (matcher, timeout) = (context.matcher, context.timeout);
        let session = self.session;
        match action {
            Action::LaunchApp(launch) => {
                if launch.clear_state {
                    self.reinstall().await?;
                }
                self.launch(launch, context.variables).await?;
            }
            Action::TapOn(target) => {
                let changed = if let Some(point) = target.selector.point {
                    let screen = self.screen(timeout).await?;
                    session
                        .tap_at(on_screen(point, screen), Settling::FirstChange)
                        .await?
                        .changed
                } else {
                    self.act(target, matcher, timeout, warnings, |r#ref| async move {
                        session.tap_with(&r#ref, Settling::FirstChange, None).await
                    })
                    .await?
                };
                if !changed {
                    warnings.push(StepWarning::NoEffect);
                }
            }
            Action::InputText(input) => {
                let text = self.resolve(&input.text, context.variables).await?;
                let replace = input.mode == Mode::Replace;
                let changed = if let Some(target) = &input.target {
                    let text = &text;
                    self.act(target, matcher, timeout, warnings, |r#ref| async move {
                        session
                            .type_text(text, &r#ref, replace, Settling::FirstChange)
                            .await
                    })
                    .await?
                } else {
                    let field = self.focused_field(timeout).await?;
                    session
                        .type_text(&text, &field, replace, Settling::FirstChange)
                        .await?
                        .changed
                };
                if !changed {
                    warnings.push(StepWarning::NoEffect);
                }
            }
            Action::HideKeyboard => {
                session.hide_keyboard(Settling::FirstChange).await?;
            }
            Action::ScrollUntilVisible(scroll) => {
                self.scroll_until_visible(scroll, matcher, warnings).await?;
            }
            Action::WaitFor(wait) if wait.state == WaitState::Visible => {
                let target = Target::new(wait.selector.clone());
                self.find(&target, matcher, true, true, timeout, warnings)
                    .await?;
            }
            Action::WaitFor(wait) => {
                self.wait_until_gone(&wait.selector, matcher, timeout)
                    .await?;
            }
            Action::AssertVisible(selector) => {
                let target = Target::new(selector.clone());
                self.find(&target, matcher, true, true, timeout, warnings)
                    .await?;
            }
            Action::AssertNotVisible(selector) => {
                self.wait_until_gone(selector, matcher, timeout).await?;
            }
            Action::AssertText(assertion) => self.assert_text(assertion, matcher, timeout).await?,
            Action::HandleAlert(response) => {
                session
                    .handle_alert(&alert_action(response), timeout, None)
                    .await?;
            }
            Action::RunFlow(call) => return self.run_called(call, context).await,
        }
        Ok(None)
    }

    /// Waits until no element matching `selector` is on screen (D27).
    async fn wait_until_gone(
        &self,
        selector: &ElementSelector,
        matcher: &SelectorMatcher,
        timeout: Duration,
    ) -> Result<(), CrampetError> {
        let report = self
            .wait_until_steady(timeout, &|snapshot| {
                Ok(matcher.matching(selector, snapshot)?.shown(true, snapshot) == Match::None)
            })
            .await?;
        if report.held {
            return Ok(());
        }
        Err(CrampetError::new(
            Code::AssertionFailed,
            format!(
                "{selector} is still on screen after {}",
                swift_duration::description(timeout)
            ),
        ))
    }

    async fn assert_text(
        &self,
        assertion: &AssertText,
        matcher: &SelectorMatcher,
        timeout: Duration,
    ) -> Result<(), CrampetError> {
        let report = self
            .wait_until_steady(timeout, &|snapshot| {
                let found = matcher
                    .matching(&assertion.selector, snapshot)?
                    .shown(true, snapshot);
                let Match::One(node) = found else {
                    return Ok(false);
                };
                matcher.accepts(node.shown_text(), &assertion.expected)
            })
            .await?;
        if report.held {
            return Ok(());
        }
        let found = matcher
            .matching(&assertion.selector, &report.snapshot)?
            .shown(true, &report.snapshot);
        let Match::One(node) = found else {
            return Err(found.miss(&assertion.selector, true, timeout));
        };
        let shown = node
            .shown_text()
            .map_or_else(|| "no text".to_owned(), |text| format!("\"{text}\""));
        Err(CrampetError::new(
            Code::AssertionFailed,
            format!(
                "{} shows {shown}, not {} (after {})",
                assertion.selector,
                assertion.expected,
                swift_duration::description(timeout)
            ),
        ))
    }

    async fn run_called(
        &mut self,
        call: &RunFlow,
        context: &StepContext<'_>,
    ) -> Result<Option<Stop>, CrampetError> {
        if context.callers.contains(&call.reference) {
            let chain: Vec<&str> = context
                .callers
                .iter()
                .chain(std::iter::once(&call.reference))
                .map(|id| id.0.as_str())
                .collect();
            return Err(CrampetError::new(
                Code::FlowInvalid,
                format!("Flows call each other in a loop: {}", chain.join(" → ")),
            ));
        }
        let flow = self.runner.flows.flow(&call.reference).await?;
        let mut values = HashMap::new();
        for (name, template) in &call.vars {
            let value = template.resolved(|variable| context.variables.value(variable))?;
            values.insert(name.clone(), value);
        }
        let variables = context.variables.overriding(values);
        Ok(self
            .run(&flow, &context.path, &variables, context.callers)
            .await)
    }
}

/// A `point` selector's normalised position (0…1) on a screen of `size`, in points.
fn on_screen(point: Point, size: Size) -> Point {
    Point::new(point.x * size.width, point.y * size.height)
}

fn alert_action(response: &AlertResponse) -> AlertAction {
    match response {
        AlertResponse::Accept => AlertAction::Accept,
        AlertResponse::Dismiss => AlertAction::Dismiss,
        AlertResponse::Tap(label) => AlertAction::TapButton(label.clone()),
    }
}
