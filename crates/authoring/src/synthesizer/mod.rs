//! Turns an approved recording into a flow draft with no model (boundary 4).

mod selectors;
mod stand_in;

use std::collections::HashMap;
use std::time::Duration;

use crampet_device::ScrollDirection;
use crampet_device::trace::{self, Check, Entry, Finish, Kind, Outcome, ProposedAssertion};
use crampet_device::{ElementFingerprint, InteractionTrace};
use crampet_flows::{
    Action, AlertResponse, AppLaunch, AssertText, Direction, ElementSelector, Flow, Grade,
    InputText, Mode, Preconditions, RunFlow, ScrollUntilVisible, SelectorKeys, Step, StepId,
    Target, Template, TextMatch, WaitFor, WaitState,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword};

use crate::invalid;
use crate::plan::Plan;
use selectors::{holds_secret, selectable};
use stand_in::stand_in;

/// Turns an approved recording into a flow draft with no model (boundary 4): the Synthesiser pass
/// (#30) only refines it, as a patch (docs/06-agents.md §1). The rules are in
/// docs/03-domain-model.md, Authoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Synthesizer {
    /// The project's `defaults.timeoutMs`: a step whose element took more than half of it to show
    /// gets its own `timeoutMs`, twice what it took.
    pub default_timeout: Duration,
}

impl Default for Synthesizer {
    fn default() -> Self {
        Self {
            default_timeout: Duration::from_secs(10),
        }
    }
}

/// What the draft is called, and how Engine launched the app before the plan's reused flows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub id: FlowId,
    pub name: String,
    pub intent: String,
    pub launch: Option<AppLaunch>,
}

impl Synthesizer {
    /// `variables` are the values of the plan's `${vars.…}` the Operator was given, by name: text
    /// it typed that is exactly one of them is written as that variable.
    ///
    /// `UNSUPPORTED` for a `long_press` or `swipe`, which flows can't say yet; `INVALID_ARGS` for
    /// a target on a system surface or one no selector finds alone; `FLOW_INVALID` when the result
    /// isn't a valid flow.
    pub fn draft(
        &self,
        header: &Header,
        plan: &Plan,
        trace: &InteractionTrace,
        variables: &HashMap<String, String>,
    ) -> Result<Flow, CrampetError> {
        self.draft_reporting(header, plan, trace, variables)
            .map(|drafted| drafted.flow)
    }

    /// `draft`, with the plan steps the draft says nothing about.
    pub fn draft_reporting(
        &self,
        header: &Header,
        plan: &Plan,
        trace: &InteractionTrace,
        variables: &HashMap<String, String>,
    ) -> Result<Drafted, CrampetError> {
        // By value; of two variables with the same value, the first name in the plan.
        let mut names: HashMap<String, String> = HashMap::new();
        for name in &plan.vars {
            if let Some(value) = variables.get(name)
                && !value.is_empty()
            {
                names.entry(value.clone()).or_insert_with(|| name.clone());
            }
        }
        let mut draft = Draft::new(self.default_timeout, header.launch.clone(), names);
        for reference in &plan.reused_flows {
            let run = RunFlow::new(reference.clone(), std::collections::BTreeMap::new())?;
            draft.append(DraftStep::new(
                Action::RunFlow(run),
                Some(format!("Run {reference}")),
                String::new(),
            ));
        }
        draft.start_group();
        let mut finish: Option<&Finish> = None;
        let mut boundaries: Vec<&str> = Vec::new();
        // The last boundary left nothing, and no action came after it.
        let mut tail_uncovered = false;
        for entry in trace.entries() {
            match entry {
                Entry::Action(action) => {
                    tail_uncovered = false;
                    draft.add(action)?;
                }
                Entry::StepBoundary {
                    intent, assertions, ..
                } => {
                    // Before the group is named: a check's scroll belongs to the step.
                    for assertion in assertions {
                        draft.add_assertion(assertion)?;
                    }
                    boundaries.push(intent);
                    tail_uncovered = !draft.end_group(intent);
                    if tail_uncovered {
                        draft.empty.push(intent.clone());
                    }
                }
                Entry::Finish(last) => finish = Some(last),
                Entry::Note { .. } | Entry::User { .. } => {}
            }
        }
        let finishing = finish.map_or(&[][..], |finish| &finish.assertions);
        // The checks of the final screen are the last step's.
        if tail_uncovered && !finishing.is_empty() {
            draft.empty.pop();
        }
        // After the last boundary: actions of a last step the Operator never marked.
        let unmarked_tail = draft.added > draft.group_added || !finishing.is_empty();
        for assertion in finishing {
            draft.add_assertion(assertion)?;
        }
        // A scroll still pending ends the recording unwritten: nothing follows it.
        let mut uncovered = std::mem::take(&mut draft.empty);
        uncovered.append(&mut draft.scroll_owned);
        uncovered.extend(unmarked(&plan.intents, &boundaries, unmarked_tail));
        let steps = draft
            .steps
            .into_iter()
            .enumerate()
            .map(|(number, step)| {
                Step::with(
                    StepId(format!("s{}", number + 1)),
                    step.intent.unwrap_or(step.description),
                    step.action,
                    false,
                    step.timeout,
                    false,
                    step.note,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let flow = Flow::with(
            header.id.clone(),
            header.name.clone(),
            header.intent.clone(),
            Vec::new(),
            Vec::new(),
            Preconditions {
                launch_app: header.launch.clone(),
                ..Preconditions::default()
            },
            steps,
        )?;
        Ok(Drafted { flow, uncovered })
    }
}

/// A flow draft and what it leaves out.
#[derive(Debug, Clone, PartialEq)]
pub struct Drafted {
    pub flow: Flow,
    /// The plan steps the draft says nothing about, as the plan words them: one the Operator
    /// marked done that left no step or check, or never marked at all. A step that finds the app
    /// already in that state leaves nothing legitimately. It can miss a skipped step when the
    /// Operator marked as many steps as the plan has, in other words.
    pub uncovered: Vec<String>,
}

/// A step before it has an id, and an intent until its plan step is known.
struct DraftStep {
    action: Action,
    /// The plan step's, or one of its own.
    intent: Option<String>,
    /// What it does, in words, for when it has no plan step or shares one.
    description: String,
    timeout: Option<Duration>,
    note: Option<String>,
    /// The element of a `waitFor` that an action on it right after makes redundant: that action
    /// waits for it anyway (D14).
    waits_for: Option<ElementSelector>,
}

impl DraftStep {
    fn new(action: Action, intent: Option<String>, description: String) -> Self {
        Self {
            action,
            intent,
            description,
            timeout: None,
            note: None,
            waits_for: None,
        }
    }
}

/// Scrolls not yet followed by a step on an element: that step's `scrollUntilVisible`, with the
/// intent of the plan step they ended in, if one ended before that element.
struct Scroll {
    direction: Direction,
    count: i64,
    intent: Option<String>,
}

struct Draft {
    timeout: Duration,
    launch: Option<AppLaunch>,
    /// Variable names by value.
    variables: HashMap<String, String>,
    steps: Vec<DraftStep>,
    /// Where the current plan step's actions start.
    group: usize,
    scroll: Option<Scroll>,
    /// The elements steps act on: the best evidence of what a screen reliably shows.
    acted: Vec<ElementFingerprint>,
    /// From a wait that left no step, for the next one: it took that long for the screen to be
    /// ready.
    held_timeout: Option<Duration>,
    /// Steps added so far, and when the current group started: a group that added none left
    /// nothing in the flow.
    added: usize,
    group_added: usize,
    /// Marked plan steps that left nothing in the draft.
    empty: Vec<String>,
    /// Marked plan steps whose only action is the scroll still pending: covered once it's
    /// written before the next element.
    scroll_owned: Vec<String>,
    /// The checks written since the last action, which a repeat of is written once.
    checked: Vec<(Check, ElementFingerprint)>,
}

impl Draft {
    fn new(
        timeout: Duration,
        launch: Option<AppLaunch>,
        variables: HashMap<String, String>,
    ) -> Self {
        Self {
            timeout,
            launch,
            variables,
            steps: Vec::new(),
            group: 0,
            scroll: None,
            acted: Vec::new(),
            held_timeout: None,
            added: 0,
            group_added: 0,
            empty: Vec::new(),
            scroll_owned: Vec::new(),
            checked: Vec::new(),
        }
    }

    fn append(&mut self, mut step: DraftStep) {
        step.timeout = step.timeout.or(self.held_timeout.take());
        self.added += 1;
        self.steps.push(step);
    }

    fn start_group(&mut self) {
        self.group = self.steps.len();
        self.group_added = self.added;
    }

    /// Names the plan step's actions: one takes the intent as it is, several each say theirs.
    /// Whether the step left anything in the draft.
    fn end_group(&mut self, intent: &str) -> bool {
        let unnamed: Vec<usize> = (self.group..self.steps.len())
            .filter(|&index| self.steps[index].intent.is_none())
            .collect();
        for &index in &unnamed {
            let step = &mut self.steps[index];
            step.intent = Some(if unnamed.len() == 1 {
                intent.to_owned()
            } else {
                format!("{intent}: {}", lowercased_first(&step.description))
            });
        }
        let mut covered = self.added > self.group_added;
        if let Some(scroll) = &mut self.scroll
            && scroll.intent.is_none()
        {
            scroll.intent = Some(intent.to_owned());
            if !covered {
                self.scroll_owned.push(intent.to_owned());
                covered = true;
            }
        }
        self.start_group();
        covered
    }

    fn add(&mut self, action: &trace::Action) -> Result<(), CrampetError> {
        self.checked.clear();
        match action.outcome() {
            Outcome::Failed { .. } | Outcome::TimedOut => return Ok(()),
            Outcome::Changed | Outcome::Unchanged => {}
        }
        let changed = *action.outcome() == Outcome::Changed;
        let target_name = action
            .target()
            .map_or_else(String::new, |target| name(&target.fingerprint));
        match action.kind() {
            Kind::Tap => self.add_on(
                action.target(),
                true,
                format!("Tap {target_name}"),
                |target| Ok(Action::TapOn(target)),
            ),
            Kind::Back => self.add_on(action.target(), true, "Go back".to_owned(), |target| {
                Ok(Action::TapOn(target))
            }),
            Kind::Fill { text: typed } => {
                let text = self.template(typed)?;
                // The intent is prose for people and agents: it names the field, never a placeholder.
                let description = if self.variables.contains_key(typed) {
                    format!("Type into {target_name}")
                } else {
                    format!("Type {} into {target_name}", quoted(typed))
                };
                self.add_on(action.target(), false, description, |target| {
                    Ok(Action::InputText(InputText::new(
                        Some(target),
                        text,
                        Mode::Replace,
                    )))
                })
            }
            Kind::FillSecret { name: secret } => {
                let text = Template::new(&format!("${{secrets.{secret}}}"))?;
                self.add_on(
                    action.target(),
                    false,
                    format!("Type into {target_name}"),
                    |target| {
                        Ok(Action::InputText(InputText::new(
                            Some(target),
                            text,
                            Mode::Replace,
                        )))
                    },
                )
            }
            Kind::LongPress | Kind::Swipe { .. } => Err(CrampetError::new(
                Code::Unsupported,
                format!(
                    "Flows can't `{}` yet, so this recording can't become a flow",
                    action.kind().tool()
                ),
            )),
            Kind::Scroll { direction } => {
                if changed {
                    self.add_scroll(*direction);
                }
                Ok(())
            }
            Kind::HideKeyboard => {
                if changed {
                    self.append(DraftStep::new(
                        Action::HideKeyboard,
                        None,
                        "Hide the keyboard".to_owned(),
                    ));
                }
                Ok(())
            }
            Kind::HandleAlert { response } => {
                self.add_alert(response);
                Ok(())
            }
            Kind::WaitFor {
                state,
                text,
                waited,
            } => self.add_wait(action.target(), *state, text.as_deref(), *waited),
            Kind::Relaunch { clear_state } => self.add_relaunch(*clear_state),
        }
    }

    fn add_scroll(&mut self, direction: ScrollDirection) {
        let direction = flow_direction(direction);
        let previous = self.scroll.take();
        let count = previous.as_ref().map_or(1, |scroll| {
            if scroll.direction == direction {
                scroll.count + 1
            } else {
                1
            }
        });
        self.scroll = Some(Scroll {
            direction,
            count,
            intent: previous.and_then(|scroll| scroll.intent),
        });
    }

    fn add_alert(&mut self, response: &trace::AlertResponse) {
        let (response, description) = match response {
            trace::AlertResponse::Accept => (AlertResponse::Accept, "Accept the alert".to_owned()),
            trace::AlertResponse::Dismiss => {
                (AlertResponse::Dismiss, "Dismiss the alert".to_owned())
            }
            trace::AlertResponse::Tap { button } => (
                AlertResponse::Tap(button.clone()),
                format!("Tap {} on the alert", quoted(button)),
            ),
        };
        self.append(DraftStep::new(
            Action::HandleAlert(response),
            None,
            description,
        ));
    }

    fn add_wait(
        &mut self,
        target: Option<&trace::Target>,
        state: trace::WaitState,
        text: Option<&str>,
        waited: Duration,
    ) -> Result<(), CrampetError> {
        let Some(selector) = self.selector_waiting_for(target, state, text)? else {
            self.held_timeout = self.timeout_after(waited);
            return Ok(());
        };
        let wait = match state {
            trace::WaitState::Visible => WaitFor::new(selector.clone(), WaitState::Visible),
            trace::WaitState::Gone => WaitFor::new(selector.clone(), WaitState::Absent),
        };
        let shown = target
            .map(|target| name(&target.fingerprint))
            .or_else(|| text.map(quoted))
            .unwrap_or_default();
        let description = if state == trace::WaitState::Visible {
            format!("Wait for {shown}")
        } else {
            format!("Wait for {shown} to go")
        };
        let mut step = DraftStep::new(Action::WaitFor(wait), None, description);
        step.timeout = self.timeout_after(waited);
        step.note = grade_note(&selector);
        if state == trace::WaitState::Visible {
            step.waits_for = Some(selector.clone());
        }
        self.flush_scroll(&Target::new(selector), &shown)?;
        self.append(step);
        Ok(())
    }

    fn add_relaunch(&mut self, clear_state: bool) -> Result<(), CrampetError> {
        // What was scrolled is gone with the app.
        if self.scroll.take().is_some() {
            self.empty.append(&mut self.scroll_owned);
        }
        let launch = AppLaunch::new(
            clear_state,
            self.launch
                .as_ref()
                .map_or_else(Vec::new, |launch| launch.arguments.clone()),
            self.launch
                .as_ref()
                .map_or_else(Default::default, |launch| launch.environment.clone()),
        )?;
        let description = if clear_state {
            "Relaunch the app with no data"
        } else {
            "Relaunch the app"
        };
        self.append(DraftStep::new(
            Action::LaunchApp(launch),
            None,
            description.to_owned(),
        ));
        Ok(())
    }

    fn add_assertion(&mut self, assertion: &ProposedAssertion) -> Result<(), CrampetError> {
        let checked = (
            assertion.check.clone(),
            assertion.target.fingerprint.clone(),
        );
        if self.checked.contains(&checked) {
            return Ok(());
        }
        self.checked.push(checked);
        let inside = match assertion.check {
            Check::Visible => stand_in(&assertion.target, &self.acted),
            Check::Text { .. } => None,
        };
        let (shown, selector, mut note) = if let Some((shown, selector)) = inside {
            let note = format!(
                "Stands in for {}, which isn't always reported",
                name(&assertion.target.fingerprint)
            );
            (shown, naming(&selector, &self.variables)?, Some(note))
        } else {
            let selector = self.selectors(&assertion.target, false)?.swap_remove(0);
            let note = grade_note(&selector);
            (assertion.target.fingerprint.clone(), selector, note)
        };
        let action = match &assertion.check {
            Check::Text { equals } if holds_secret(equals) => {
                note = Some(
                    "The text holds a secret, which flows can't assert: this checks the element \
                     shows"
                        .to_owned(),
                );
                Action::AssertVisible(selector.clone())
            }
            Check::Text { equals } => {
                let expected = self.template(equals)?;
                Action::AssertText(AssertText::new(
                    selector.clone(),
                    TextMatch::Equals(expected),
                )?)
            }
            Check::Visible => Action::AssertVisible(selector.clone()),
        };
        self.flush_scroll(&Target::new(selector), &name(&shown))?;
        let mut step = DraftStep::new(action, Some(assertion.intent.clone()), String::new());
        step.note = note;
        self.append(step);
        Ok(())
    }

    /// What a `wait_for` waits for: `None` when no step can say it, and the wait's time goes to
    /// the next step. The `handleAlert` after a wait on a system surface waits for it anyway, and
    /// text with no element can't be told from a label, or from several matches, except by its
    /// absence.
    fn selector_waiting_for(
        &self,
        target: Option<&trace::Target>,
        state: trace::WaitState,
        text: Option<&str>,
    ) -> Result<Option<ElementSelector>, CrampetError> {
        if let Some(target) = target {
            return if target.fingerprint.is_system {
                Ok(None)
            } else {
                Ok(Some(self.selectors(target, false)?.swap_remove(0)))
            };
        }
        let Some(text) = text.and_then(selectable) else {
            return Ok(None);
        };
        if state != trace::WaitState::Gone {
            return Ok(None);
        }
        let selector = ElementSelector::new(SelectorKeys {
            text: Some(selectors::literal(text)),
            ..SelectorKeys::default()
        })?;
        Ok(Some(naming(&selector, &self.variables)?))
    }

    fn selectors(
        &self,
        target: &trace::Target,
        allowing_point: bool,
    ) -> Result<Vec<ElementSelector>, CrampetError> {
        selectors::selectors(target, allowing_point)?
            .iter()
            .map(|selector| naming(selector, &self.variables))
            .collect()
    }

    /// A step on the element `target` names, after the scrolls that brought it into view and in
    /// place of a wait for it.
    fn add_on(
        &mut self,
        target: Option<&trace::Target>,
        allowing_point: bool,
        description: String,
        action: impl FnOnce(Target) -> Result<Action, CrampetError>,
    ) -> Result<(), CrampetError> {
        // `trace::Action::new` checks this, but a decoded trace doesn't go through it.
        let Some(target) = target else {
            return Err(invalid("A traced action has lost the element it acted on"));
        };
        let selectors = self.selectors(target, allowing_point)?;
        let primary = selectors[0].clone();
        // A fallback is only worth it for an identifier: a positional one would hide drift.
        let fallback = if primary.grade() == Grade::A {
            selectors
                .iter()
                .find(|selector| selector.grade() == Grade::B)
                .cloned()
        } else {
            None
        };
        let step_target = Target::with_fallbacks(primary.clone(), fallback.into_iter().collect());
        self.flush_scroll(&step_target, &name(&target.fingerprint))?;
        self.acted.push(target.fingerprint.clone());
        let mut step = DraftStep::new(action(step_target)?, None, description);
        step.note = grade_note(&primary);
        if self.steps.len() > self.group
            && let Some(last) = self.steps.last()
            && last.waits_for.as_ref() == Some(&primary)
        {
            step.timeout = last.timeout;
            self.steps.pop();
        }
        self.append(step);
        Ok(())
    }

    fn flush_scroll(&mut self, target: &Target, name: &str) -> Result<(), CrampetError> {
        let Some(scroll) = self.scroll.take() else {
            return Ok(());
        };
        self.scroll_owned.clear();
        if target.selector.point.is_some() {
            return Err(invalid(format!(
                "Flows can't scroll to {name}: only a point on the screen finds it"
            ))
            .with_hint("Give it an accessibility identifier"));
        }
        let max_scrolls = ScrollUntilVisible::DEFAULT_MAX_SCROLLS.max(scroll.count * 2);
        // Not `append`: a held timeout is for the step this scroll comes before.
        self.added += 1;
        self.steps.push(DraftStep::new(
            Action::ScrollUntilVisible(ScrollUntilVisible::new(
                target.clone(),
                scroll.direction,
                max_scrolls,
            )?),
            scroll.intent,
            format!("Scroll to {name}"),
        ));
        Ok(())
    }

    /// Twice what the trace waited, in whole seconds, when that's more than the default.
    fn timeout_after(&self, waited: Duration) -> Option<Duration> {
        let needed = waited * 2;
        if needed <= self.timeout {
            return None;
        }
        // Swift's `Duration.milliseconds` truncates.
        let milliseconds = u64::try_from(needed.as_millis()).unwrap_or(u64::MAX);
        Some(Duration::from_secs(milliseconds.div_ceil(1000)))
    }

    /// `${vars.NAME}` for text that is exactly that variable's value, else this text as it is.
    fn template(&self, text: &str) -> Result<Template, CrampetError> {
        template(text, &self.variables)
    }
}

fn template(text: &str, variables: &HashMap<String, String>) -> Result<Template, CrampetError> {
    match variables.get(text) {
        Some(name) => Template::new(&format!("${{vars.{name}}}")),
        None => Ok(Template::literal(text)),
    }
}

/// This selector with each label and text that is exactly a plan variable's value written as
/// that variable, as typed text is. Identifiers stay: they don't change between environments.
fn naming(
    selector: &ElementSelector,
    variables: &HashMap<String, String>,
) -> Result<ElementSelector, CrampetError> {
    let relations = selector
        .relations
        .iter()
        .map(|(relation, other)| Ok((*relation, naming(other, variables)?)))
        .collect::<Result<_, CrampetError>>()?;
    ElementSelector::new(SelectorKeys {
        identifier: selector.identifier.clone(),
        role: selector.role,
        label: selector
            .label
            .as_ref()
            .map(|label| naming_text(label, variables))
            .transpose()?,
        text: selector
            .text
            .as_ref()
            .map(|text| naming_text(text, variables))
            .transpose()?,
        value: selector.value.clone(),
        index: selector.index,
        relations,
        point: selector.point,
    })
}

fn naming_text(
    text: &TextMatch,
    variables: &HashMap<String, String>,
) -> Result<TextMatch, CrampetError> {
    if let TextMatch::Equals(template_) = text
        && let [crampet_flows::Part::Literal(literal)] = template_.parts.as_slice()
    {
        return Ok(TextMatch::Equals(template(literal, variables)?));
    }
    Ok(text.clone())
}

/// Says why a positional or coordinate selector was the best synthesis found.
fn grade_note(selector: &ElementSelector) -> Option<String> {
    match selector.grade() {
        Grade::D => Some("Grade D selector: by position, nothing names this element alone".into()),
        Grade::F => {
            Some("Grade F selector: a point on the screen, nothing names this element".into())
        }
        Grade::A | Grade::B | Grade::C => None,
    }
}

/// How a step's description names an element: what a user reads first. A label or text that
/// is a `${…}` placeholder (redaction put it there) is skipped: intents are prose, never templates.
fn name(fingerprint: &ElementFingerprint) -> String {
    [
        &fingerprint.label,
        &fingerprint.text,
        &fingerprint.identifier,
    ]
    .into_iter()
    .flatten()
    .find(|text| !crate::is_blank(text) && !text.contains("${"))
    .map_or_else(
        || format!("the {}", fingerprint.role.as_str()),
        |text| quoted(text),
    )
}

fn flow_direction(direction: ScrollDirection) -> Direction {
    match direction {
        ScrollDirection::Up => Direction::Up,
        ScrollDirection::Down => Direction::Down,
        ScrollDirection::Left => Direction::Left,
        ScrollDirection::Right => Direction::Right,
    }
}

fn quoted(text: &str) -> String {
    format!("“{text}”")
}

/// Our own descriptions start with an ASCII word, so the first `char` is Swift's first
/// `Character`.
fn lowercased_first(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(characters).collect()
    })
}

/// The plan's steps no boundary names, trimmed and case-insensitively (the Operator may
/// paraphrase), once per boundary; none when there are as many boundaries as steps, as the
/// words then differ rather than a step. The last step counts as covered when `unmarked_tail`:
/// `finish` checked something, or actions came after the last boundary.
fn unmarked(plan: &[String], boundaries: &[&str], unmarked_tail: bool) -> Vec<String> {
    if boundaries.len() >= plan.len() {
        return Vec::new();
    }
    let mut left: Vec<String> = boundaries
        .iter()
        .map(|boundary| boundary.trim().to_lowercase())
        .collect();
    let mut missing: Vec<String> = Vec::new();
    for (number, step) in plan.iter().enumerate() {
        let key = step.trim().to_lowercase();
        if let Some(found) = left.iter().position(|boundary| *boundary == key) {
            left.swap_remove(found);
        } else if !(unmarked_tail && number + 1 == plan.len()) {
            missing.push(step.clone());
        }
    }
    missing
}
