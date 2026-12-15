//! Finding a step's element: waiting for it (D14), holding still after an action that ended
//! mid-transition (#245), and answering known interruptions meanwhile (D15).

use std::future::Future;
use std::time::Duration;

use crampet_device::{
    ActionReport, AlertAction, DeviceAlert, ElementNode, ElementRef, ScrollDirection, Snapshot,
    WaitReport,
};
use crampet_flows::{Direction, ElementSelector, ScrollUntilVisible, Target};
use crampet_primitives::error::Code;
use crampet_primitives::wire::swift_duration;
use crampet_primitives::{CrampetError, Keyword, Role, Size};
use tokio::time::Instant;

use super::{FlowExecution, is_refusal};
use crate::matcher::{Match, SelectorMatcher, Source};
use crate::result::StepWarning;

/// How many known interruptions one step may answer before the prompt counts as in the way.
const MAX_INTERRUPTIONS: usize = 5;
/// How long a step that reads one screen waits at most for it to go quiet after an action that
/// ended mid-transition: an agent's action waits as long by default (D9).
const QUIET_TIMEOUT: Duration = Duration::from_secs(3);

/// A condition on one snapshot, for `wait_until_steady`.
type Condition<'c> = &'c (dyn Fn(&Snapshot) -> Result<bool, CrampetError> + Send + Sync);

/// The one element a target shows in a snapshot, unless a prompt covers it, with what it showed
/// for the error when there's none, and the fallback that found it, if one did.
struct Located<'a> {
    node: Option<&'a ElementNode>,
    shown: Match<'a>,
    fallback: Option<usize>,
}

impl FlowExecution<'_> {
    /// Waits until `target` matches exactly one element (on screen, when `on_screen`; D27) that
    /// no prompt covers, answering known interruptions meanwhile (D15). A prompt's elements still
    /// show in the app's tree, so one covering the target counts as the target not being there
    /// yet. A fallback match is recorded as drift, from the screen returned alone. Returns the
    /// element, the screen it was found on and whether that screen was reused.
    ///
    /// `reusing_latest` looks first at the screen the session committed a moment ago (the last
    /// action's), which saves a snapshot per step. Only a match on it counts, and `reused` says
    /// so: the element may have gone since, so the driver may refuse an action on it. Anything
    /// else is looked for on new snapshots.
    ///
    /// When the latest screen was committed before it was quiet (`Settling::FirstChange`), the
    /// target must hold the same frame on two snapshots in a row, that screen counting as the
    /// first only while it's recent, so neither an action nor an assertion lands on an element
    /// of the outgoing screen mid-transition (#245). A screen committed settled needs one
    /// sighting.
    pub(super) async fn find(
        &mut self,
        target: &Target,
        matcher: &SelectorMatcher,
        on_screen: bool,
        reusing_latest: bool,
        timeout: Duration,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<(ElementNode, Snapshot, bool), CrampetError> {
        let committed = self.session.latest_committed().await?;
        let mut must_hold_still = committed.as_ref().is_some_and(|c| !c.is_settled);
        let mut first_sighting = None;
        if reusing_latest && let Some(recent) = committed.as_ref().and_then(|c| c.recent()) {
            let found = locate(target, matcher, on_screen, recent)?;
            if let Some(node) = found.node {
                if !must_hold_still {
                    record_drift(warnings, found.fallback);
                    tracing::debug!(
                        outcome = "found",
                        candidates = 1,
                        reused = true,
                        "selector resolved"
                    );
                    return Ok((node.clone(), recent.clone(), true));
                }
                first_sighting = Some(recent.clone());
            }
        }
        let deadline = Instant::now() + timeout;
        let mut interruptions = 0;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let confirms = must_hold_still;
            let report = self
                .session
                .wait_until_compared(remaining, first_sighting.clone(), |snapshot, previous| {
                    let Some(found) = shown_target(snapshot, target, matcher, on_screen)? else {
                        return Ok(shows_prompt(snapshot));
                    };
                    if !confirms {
                        return Ok(true);
                    }
                    // The same element, not only the same frame: the outgoing screen's may sit
                    // where the incoming one's does.
                    Ok(match previous {
                        Some(previous) => shown_target(previous, target, matcher, on_screen)?
                            .is_some_and(|before| holds_still(before, found)),
                        None => false,
                    })
                })
                .await?;
            let found = locate(target, matcher, on_screen, &report.snapshot)?;
            if let Some(node) = found.node {
                if !report.held && confirms {
                    return Err(CrampetError::new(
                        Code::TargetNotFound,
                        format!(
                            "{} matched, but kept moving for {}",
                            target.selector,
                            swift_duration::description(timeout)
                        ),
                    )
                    .with_hint("The screen never settled long enough to rely on where it is"));
                }
                record_drift(warnings, found.fallback);
                tracing::debug!(
                    outcome = "found",
                    candidates = 1,
                    reused = false,
                    interruptions,
                    "selector resolved"
                );
                return Ok((node.clone(), report.snapshot.clone(), false));
            }
            // Whatever was committed before is settled by now: an answered prompt needs one
            // sighting.
            (must_hold_still, first_sighting) = (false, None);
            if shows_prompt(&report.snapshot) && interruptions < MAX_INTERRUPTIONS {
                interruptions += 1;
                tracing::debug!(attempt = interruptions, "answering an interruption");
                self.answer_interruption(warnings).await?;
                continue;
            }
            let (outcome, candidates) = found.shown.outcome();
            tracing::debug!(outcome, candidates, interruptions, "selector resolved");
            return Err(found.shown.miss(&target.selector, on_screen, timeout));
        }
    }

    /// Polls until `condition` holds, on two snapshots in a row after an action that ended
    /// mid-transition (#245): what one snapshot of a moving screen lacks may still be on its way
    /// in. After a settled one, a single new snapshot is enough. When the deadline falls between
    /// the two (a timeout shorter than a snapshot, too), one more poll decides.
    pub(super) async fn wait_until_steady(
        &self,
        timeout: Duration,
        condition: Condition<'_>,
    ) -> Result<WaitReport, CrampetError> {
        let confirms = self
            .session
            .latest_committed()
            .await?
            .is_some_and(|committed| !committed.is_settled);
        let steady = |snapshot: &Snapshot, previous: Option<&Snapshot>| {
            if !condition(snapshot)? {
                return Ok(false);
            }
            if !confirms {
                return Ok(true);
            }
            previous.map_or(Ok(false), condition)
        };
        let report = self
            .session
            .wait_until_compared(timeout, None, steady)
            .await?;
        if !confirms || report.held || !condition(&report.snapshot)? {
            return Ok(report);
        }
        self.session
            .wait_until_compared(Duration::ZERO, Some(report.snapshot), steady)
            .await
    }

    /// A new screen for a step that reads one without waiting for a target to hold still (a
    /// scroll, the focused field). After an action that ended mid-transition (#245), the first
    /// that agrees with the one before it, or the last at `QUIET_TIMEOUT` or the step's
    /// `timeout`.
    pub(super) async fn settled_screen(&self, timeout: Duration) -> Result<Snapshot, CrampetError> {
        let settled = self
            .session
            .latest_committed()
            .await?
            .is_none_or(|committed| committed.is_settled);
        if settled {
            return self.session.observe().await;
        }
        self.quiet_screen(timeout).await
    }

    /// The size of the screen, for a `point` tap: off the latest snapshot when it's settled,
    /// after waiting for a quiet one otherwise, so the tap doesn't land mid-transition.
    pub(super) async fn screen(&self, timeout: Duration) -> Result<Size, CrampetError> {
        match self.session.latest_committed().await? {
            Some(committed) if committed.is_settled => Ok(committed.snapshot.screen),
            _ => Ok(self.quiet_screen(timeout).await?.screen),
        }
    }

    async fn quiet_screen(&self, timeout: Duration) -> Result<Snapshot, CrampetError> {
        let report = self
            .session
            .wait_until_compared(timeout.min(QUIET_TIMEOUT), None, |snapshot, previous| {
                Ok(previous.is_some_and(|previous| snapshot.same_content(previous, false)))
            })
            .await?;
        Ok(report.snapshot)
    }

    /// Finds `target` and does `action` on it within `timeout`, and returns whether the screen
    /// changed.
    /// - When the driver refuses (the element moved, went or is covered since it was found), it
    ///   finds the element again on a new snapshot and retries; past the timeout too when the
    ///   element came from a reused snapshot, whose age is no fault of the app's.
    /// - When a known interruption showed up during the action, it answers it (D15). If the
    ///   screen is then as it was before, the prompt swallowed the action, so it's done again; an
    ///   action that changed anything is never repeated.
    pub(super) async fn act<F, Fut>(
        &mut self,
        target: &Target,
        matcher: &SelectorMatcher,
        timeout: Duration,
        warnings: &mut Vec<StepWarning>,
        mut action: F,
    ) -> Result<bool, CrampetError>
    where
        F: FnMut(ElementRef) -> Fut + Send,
        Fut: Future<Output = Result<ActionReport, CrampetError>> + Send,
    {
        let deadline = Instant::now() + timeout;
        let mut was_refused = false;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let (node, before, reused) = self
                .find(target, matcher, false, !was_refused, remaining, warnings)
                .await?;
            let report = match action(node.r#ref.clone()).await {
                Ok(report) => report,
                Err(error) if is_refusal(error.code) && (reused || Instant::now() < deadline) => {
                    was_refused = true;
                    tracing::debug!(code = ?error.code, "driver refused the action, finding the element again");
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !shows_prompt(&report.snapshot) {
                return Ok(report.changed);
            }
            let Some(after) = self.answer_if_known(warnings).await? else {
                return Ok(report.changed);
            };
            let unchanged = after.same_content(&before, false);
            if unchanged && Instant::now() < deadline {
                tracing::debug!("a prompt swallowed the action, repeating it");
                continue;
            }
            return Ok(!unchanged);
        }
    }

    /// Scrolls until `scroll`'s target is on screen (D27), at most `max_scrolls` times; stops
    /// early when a scroll moves nothing, as the content is at its end.
    pub(super) async fn scroll_until_visible(
        &mut self,
        scroll: &ScrollUntilVisible,
        matcher: &SelectorMatcher,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<(), CrampetError> {
        let mut snapshot = self.settled_screen(QUIET_TIMEOUT).await?;
        let (mut scrolls, mut interruptions) = (0, 0);
        loop {
            let found = locate(&scroll.target, matcher, true, &snapshot)?;
            if found.node.is_some() {
                record_drift(warnings, found.fallback);
                return Ok(());
            }
            if shows_prompt(&snapshot) && interruptions < MAX_INTERRUPTIONS {
                interruptions += 1;
                snapshot = match self.answer_interruption(warnings).await? {
                    Some(after) => after,
                    None => self.session.observe().await?,
                };
                continue;
            }
            if scrolls >= scroll.max_scrolls {
                return Err(found
                    .shown
                    .miss_after_scrolls(&scroll.target.selector, true, scrolls));
            }
            let report = self
                .session
                .scroll_patiently(scroll_direction(scroll.direction), None)
                .await?;
            scrolls += 1;
            tracing::debug!(scrolls, moved = report.changed, "scrolled");
            if !report.changed {
                if let Match::Ambiguous(_) = found.shown {
                    return Err(found.shown.miss_after_scrolls(
                        &scroll.target.selector,
                        true,
                        scrolls,
                    ));
                }
                return Err(CrampetError::new(
                    Code::TargetNotFound,
                    format!(
                        "{} isn't on screen, and scrolling {} reached the end after {scrolls} \
                         scroll{}",
                        scroll.target.selector,
                        scroll.direction.as_str(),
                        if scrolls == 1 { "" } else { "s" }
                    ),
                ));
            }
            snapshot = report.snapshot;
        }
    }

    // Interruptions

    /// Answers the prompt showing when it's a known interruption; returns the screen after, or
    /// `None` when it didn't. Any other prompt is left alone: after an action it may well be the
    /// journey's next screen.
    async fn answer_if_known(
        &self,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<Option<Snapshot>, CrampetError> {
        if self.runner.configuration.interruptions.is_empty() {
            return Ok(None);
        }
        let Some(alert) = self.session.alert().await? else {
            return Ok(None);
        };
        self.answer(alert, warnings).await
    }

    /// Answers the prompt showing when it's a known interruption; returns the screen after, or
    /// `None` when the prompt was gone already and the caller should look again. Fails with
    /// `TARGET_NOT_FOUND` for any other prompt: it's in the way, and the runner never guesses an
    /// answer (D15).
    async fn answer_interruption(
        &self,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<Option<Snapshot>, CrampetError> {
        let Some(alert) = self.session.alert().await? else {
            return Ok(None);
        };
        let title = alert
            .title
            .as_ref()
            .map_or_else(|| "untitled".to_owned(), |title| format!("\"{title}\""));
        let buttons: Vec<String> = alert
            .buttons
            .iter()
            .map(|button| format!("\"{button}\""))
            .collect();
        match self.answer(alert.clone(), warnings).await? {
            Some(after) => Ok(Some(after)),
            None => Err(CrampetError::new(
                Code::TargetNotFound,
                format!(
                    "A prompt is in the way: {title} with buttons {}",
                    buttons.join(", ")
                ),
            )
            .with_hint(
                "Answer it with a handleAlert step, or list it under interruptions in \
                 crampet.yaml",
            )),
        }
    }

    /// Answers `alert` when it's a known interruption, and records it; returns the screen after,
    /// or `None` when it isn't one.
    async fn answer(
        &self,
        alert: DeviceAlert,
        warnings: &mut Vec<StepWarning>,
    ) -> Result<Option<Snapshot>, CrampetError> {
        let Some(interruption) = self
            .runner
            .configuration
            .interruptions
            .iter()
            .find(|interruption| interruption.matches(&alert))
        else {
            return Ok(None);
        };
        let action = AlertAction::TapButton(interruption.press.clone());
        let report = self
            .session
            .handle_alert(&action, Duration::from_secs(2), None)
            .await?;
        warnings.push(StepWarning::Interruption {
            alert,
            pressed: interruption.press.clone(),
        });
        Ok(Some(report.snapshot))
    }
}

/// Records a fallback match as drift, once per fallback.
fn record_drift(warnings: &mut Vec<StepWarning>, fallback: Option<usize>) {
    let Some(fallback) = fallback else {
        return;
    };
    let drift = StepWarning::SelectorDrift { fallback };
    if !warnings.contains(&drift) {
        warnings.push(drift);
    }
}

/// The one element `target` shows in `snapshot` (on screen, when `on_screen`; D27), unless a
/// prompt covers it, with what it showed for the error when there's none, and the fallback that
/// found it, if one did.
fn locate<'a>(
    target: &Target,
    matcher: &SelectorMatcher,
    on_screen: bool,
    snapshot: &'a Snapshot,
) -> Result<Located<'a>, CrampetError> {
    let (found, source) = matcher.matching_target(target, snapshot)?;
    let shown = found.shown(on_screen, snapshot);
    let node = match shown {
        Match::One(node) if !prompt_covers(snapshot, node) => node,
        _ => {
            return Ok(Located {
                node: None,
                shown,
                fallback: None,
            });
        }
    };
    let fallback = match source {
        Source::Fallback(index) => Some(index),
        Source::Selector => None,
    };
    Ok(Located {
        node: Some(node),
        shown,
        fallback,
    })
}

/// The one element `target` shows in `snapshot` (on screen, when `on_screen`) that no prompt
/// covers.
fn shown_target<'a>(
    snapshot: &'a Snapshot,
    target: &Target,
    matcher: &SelectorMatcher,
    on_screen: bool,
) -> Result<Option<&'a ElementNode>, CrampetError> {
    let (found, _) = matcher.matching_target(target, snapshot)?;
    Ok(match found.shown(on_screen, snapshot) {
        Match::One(node) if !prompt_covers(snapshot, node) => Some(node),
        _ => None,
    })
}

/// Whether `other`, on the next snapshot, is the element `node` where it was.
fn holds_still(node: &ElementNode, other: &ElementNode) -> bool {
    node.frame == other.frame
        && node.role == other.role
        && node.identifier == other.identifier
        && node.label == other.label
        && node.text == other.text
}

/// Whether a prompt is showing: a system one, or an alert or sheet in the app's tree. iOS 27
/// puts its "Save Password?" sheet in the app's tree, and the rest of the app leaves the tree
/// while it shows (measured 2026-10-12).
fn shows_prompt(snapshot: &Snapshot) -> bool {
    !snapshot.system.is_empty() || !app_prompts(snapshot).is_empty()
}

/// Whether a prompt is over `node`: any system prompt, or one in the app's tree that `node`
/// isn't part of.
fn prompt_covers(snapshot: &Snapshot, node: &ElementNode) -> bool {
    if !snapshot.system.is_empty() {
        return true;
    }
    let prompts = app_prompts(snapshot);
    !prompts.is_empty()
        && !prompts.iter().any(|prompt| {
            prompt
                .pre_order()
                .iter()
                .any(|inner| inner.r#ref == node.r#ref)
        })
}

fn app_prompts(snapshot: &Snapshot) -> Vec<&ElementNode> {
    snapshot
        .root
        .pre_order()
        .into_iter()
        .filter(|node| matches!(node.role, Role::Alert | Role::Sheet))
        .collect()
}

fn scroll_direction(direction: Direction) -> ScrollDirection {
    match direction {
        Direction::Up => ScrollDirection::Up,
        Direction::Down => ScrollDirection::Down,
        Direction::Left => ScrollDirection::Left,
        Direction::Right => ScrollDirection::Right,
    }
}

/// Why a wait for exactly one match ended without one (D14).
pub trait Missing {
    fn miss(&self, selector: &ElementSelector, on_screen: bool, timeout: Duration) -> CrampetError;

    fn miss_after_scrolls(
        &self,
        selector: &ElementSelector,
        on_screen: bool,
        scrolls: i64,
    ) -> CrampetError;
}

impl Missing for Match<'_> {
    #[track_caller]
    fn miss(&self, selector: &ElementSelector, on_screen: bool, timeout: Duration) -> CrampetError {
        missed(
            self,
            selector,
            on_screen,
            &format!("after {}", swift_duration::description(timeout)),
        )
    }

    #[track_caller]
    fn miss_after_scrolls(
        &self,
        selector: &ElementSelector,
        on_screen: bool,
        scrolls: i64,
    ) -> CrampetError {
        let plural = if scrolls == 1 { "" } else { "s" };
        missed(
            self,
            selector,
            on_screen,
            &format!("after {scrolls} scroll{plural}"),
        )
    }
}

#[track_caller]
fn missed(
    found: &Match<'_>,
    selector: &ElementSelector,
    on_screen: bool,
    when: &str,
) -> CrampetError {
    let place = if on_screen { "on screen" } else { "in the app" };
    if let Match::Ambiguous(nodes) = found {
        CrampetError::new(
            Code::AmbiguousSelector,
            format!("{} elements {place} match {selector} {when}", nodes.len()),
        )
        .with_hint("Add keys, a relation or an index to pick one")
    } else {
        CrampetError::new(
            Code::TargetNotFound,
            format!("Nothing {place} matches {selector} {when}"),
        )
    }
}
