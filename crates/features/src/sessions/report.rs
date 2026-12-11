//! `RunReportView.swift`: a run session's page, as the prototype's run. What ran and where, the
//! session's phases, its flows, the chosen flow's steps and the log. The chosen flow is the
//! running one until another is clicked. With its evidence, an Evidence tab beside the run lists
//! the files it wrote.

use std::ops::Range;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, HighlightStyle, SharedString, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, HairlineDivider, KeyHint, Page, Panel, SelectableText,
    Shortcut, Space, StatusBadge, StatusDot, StatusTone, Stroke, TabPicker, TextStyle, Theme,
    TypeStyled, panel_end, wash,
};
use crampet_engine::progress::LogLine;
use crampet_engine::progress::{ProgressFlow, ProgressStep};
use crampet_execution::StepStatus;
use crampet_primitives::FlowId;
use crampet_workspace::runs::{RunModel, RunViewState};
use crampet_workspace::window::SessionTab;

use crate::presentation::{
    PhaseMark, brief, brief_ms, elapsed, flow_tone, phase_marks, result_title, result_tone,
    run_setup_line, run_status_title, run_status_tone, run_title, step_tone,
};
use crampet_design_system::code_chip;

/// What a view showing a run report does when it's used.
pub trait ReportHost: Sized + 'static {
    /// Shows `flow`'s steps.
    fn choose_flow(&mut self, flow: FlowId, cx: &mut Context<Self>);

    /// Stops the session; only called when the report was given `can_cancel`.
    fn cancel_session(&mut self, _cx: &mut Context<Self>) {}

    /// Shows the run or its evidence; only called when the report was given evidence.
    fn select_tab(&mut self, _tab: SessionTab, _cx: &mut Context<Self>) {}
}

/// The page's evidence tab: its count, which tab shows, and the tab's content.
pub struct ReportEvidence {
    pub count: usize,
    pub tab: SessionTab,
    pub content: Option<AnyElement>,
}

impl std::fmt::Debug for ReportEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReportEvidence")
            .field("count", &self.count)
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

/// The run's page.
pub struct RunReport<'a> {
    pub run: &'a RunModel,
    /// The page's title before any flow has started.
    pub title: SharedString,
    pub caption: Option<SharedString>,
    /// Stops the session; a page that can't has none, as a recorded log's.
    pub can_cancel: bool,
    pub chosen: Option<&'a FlowId>,
    /// Without it, the run's page lists the evidence's paths.
    pub evidence: Option<ReportEvidence>,
    pub now: SystemTime,
}

impl std::fmt::Debug for RunReport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunReport")
            .field("title", &self.title)
            .field("caption", &self.caption)
            .field("can_cancel", &self.can_cancel)
            .field("chosen", &self.chosen)
            .finish_non_exhaustive()
    }
}

impl RunReport<'_> {
    pub fn render<V: ReportHost>(self, cx: &mut Context<V>) -> Page {
        let theme = cx.theme();
        let state = &self.run.state;
        let mut page = Page::new("run-report")
            .header(self.header(theme, cx))
            .child(phase_stepper(state, theme));
        let mut evidence_content = None;
        let mut shows_evidence = false;
        let has_evidence = self.evidence.is_some();
        if let Some(evidence) = self.evidence {
            shows_evidence = evidence.tab == SessionTab::Evidence;
            evidence_content = evidence.content;
            let view = cx.entity().downgrade();
            page = page.child(
                TabPicker::new(
                    "session-tab",
                    ["Run".to_owned(), format!("Evidence {}", evidence.count)],
                )
                .selected(usize::from(shows_evidence))
                .on_select(move |index, _, cx| {
                    let tab = if index == 0 {
                        SessionTab::Run
                    } else {
                        SessionTab::Evidence
                    };
                    let _ = view.update(cx, |view, cx| view.select_tab(tab, cx));
                }),
            );
        }
        if shows_evidence {
            page.children(evidence_content)
        } else {
            page.children(run_content(self.run, self.chosen, has_evidence, theme, cx))
        }
    }

    fn header<V: ReportHost>(&self, theme: Theme, cx: &mut Context<V>) -> Div {
        let state = &self.run.state;
        let title = run_title(state).map_or_else(|| self.title.clone(), SharedString::from);
        let clock = match state.duration() {
            Some(duration) => Some(brief(duration)),
            None => state
                .started_at
                .filter(|_| !state.phase().is_terminal())
                .map(|at| elapsed(self.now.duration_since(at).unwrap_or_default())),
        };
        let cancel = (self.can_cancel && !state.phase().is_terminal()).then(|| {
            Button::new("cancel-session", "Cancel")
                .kind(ButtonKind::Destructive)
                .icon(Icon::X)
                .trailing(KeyHint::shortcut(Shortcut::cancel_action()))
                .help(format!(
                    "Stop the run and shut its driver down ({})",
                    Shortcut::command('.').label()
                ))
                .on_click(cx.listener(|view: &mut V, _, _, cx| view.cancel_session(cx)))
        });
        div()
            .flex()
            .items_start()
            .gap(Space::LG)
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_subtle())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(run_setup_line(state)),
                    )
                    .children(self.caption.clone().map(|caption| {
                        div()
                            .code_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            // Its end tells one run's folder from another's.
                            .text_ellipsis_start()
                            .child(SelectableText::new("run-caption", caption))
                    })),
            )
            .child(div().flex_1().min_w(Space::MD))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(Space::SM)
                    .child(StatusBadge::new(
                        run_status_title(state),
                        run_status_tone(state),
                    ))
                    .children(
                        clock.map(|clock| div().code().text_color(theme.ink_subtle()).child(clock)),
                    )
                    .children(cancel),
            )
    }
}

fn run_content<V: ReportHost>(
    run: &RunModel,
    chosen: Option<&FlowId>,
    has_evidence: bool,
    theme: Theme,
    cx: &mut Context<V>,
) -> Vec<AnyElement> {
    let state = &run.state;
    let mut content = Vec::new();
    if let Some(failure) = &run.failure {
        content.push(
            Panel::new()
                .child(failure_message(
                    "Can't Read the Log",
                    &failure.message,
                    theme,
                ))
                .into_any_element(),
        );
    }
    if let Some(error) = &state.error {
        content.push(
            Panel::new()
                .child(failure_message("The Session Failed", &error.message, theme))
                .into_any_element(),
        );
    }
    if !state.flows.is_empty() {
        let shown = shown_flow(state, chosen);
        content.push(flows_panel(state, shown.map(|f| &f.id), theme, cx).into_any_element());
        if let Some(shown) = shown {
            content.push(steps_panel(shown, state, theme).into_any_element());
        }
        let paths: Vec<&String> = state
            .artifacts
            .iter()
            .chain(shown.iter().flat_map(|f| f.artifacts.iter()))
            .collect();
        if !has_evidence && !paths.is_empty() {
            content.push(evidence_panel(&paths, theme).into_any_element());
        }
    }
    if !state.log.is_empty() {
        content.push(log_panel(&state.log, theme).into_any_element());
    }
    content
}

/// The clicked flow, else the running one, else the first that failed, else the first.
fn shown_flow<'a>(state: &'a RunViewState, chosen: Option<&FlowId>) -> Option<&'a ProgressFlow> {
    state
        .flows
        .iter()
        .find(|f| Some(&f.id) == chosen)
        .or_else(|| state.running())
        .or_else(|| {
            state
                .flows
                .iter()
                .find(|f| flow_tone(f) == StatusTone::Fail)
        })
        .or_else(|| state.flows.first())
}

/// The session's state machine as a rail: Queued → Building → Preparing Device → Executing →
/// Completed, with where an error or a cancel stopped it.
fn phase_stepper(state: &RunViewState, theme: Theme) -> Div {
    let marks = phase_marks(state);
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .overflow_hidden()
        .children(
            marks
                .into_iter()
                .enumerate()
                .flat_map(|(index, (title, mark))| {
                    let rail = (index > 0).then(|| {
                        div()
                            .flex_none()
                            .w(Space::XL)
                            .h(Stroke::HAIRLINE)
                            .bg(theme.hairline_strong())
                            .into_any_element()
                    });
                    rail.into_iter().chain(Some(
                        phase_mark(index, title, mark, theme).into_any_element(),
                    ))
                }),
        )
}

fn phase_mark(index: usize, title: &'static str, mark: PhaseMark, theme: Theme) -> Div {
    const DIAMETER: f32 = 18.;
    let (fill, stroke) = match mark {
        PhaseMark::Done => (Some(wash(theme.pass())), theme.pass()),
        PhaseMark::Failed => (Some(wash(theme.fail())), theme.fail()),
        PhaseMark::Now => (None, theme.running()),
        PhaseMark::Stopped | PhaseMark::Pending => (None, theme.hairline_strong()),
    };
    let glyph = |icon: Icon, color| icon.image().size(px(10.)).color(color).into_any_element();
    let inner = match mark {
        PhaseMark::Done => Some(glyph(Icon::Check, theme.pass())),
        PhaseMark::Failed => Some(glyph(Icon::X, theme.fail())),
        PhaseMark::Stopped => Some(glyph(Icon::Minus, theme.ink_muted())),
        PhaseMark::Now => Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(6.))
                .child(StatusDot::new(("phase-now", index), StatusTone::Running))
                .into_any_element(),
        ),
        PhaseMark::Pending => None,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(Space::SM)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(DIAMETER))
                .rounded_full()
                .border(px(1.5))
                .border_color(stroke)
                .when_some(fill, gpui::Styled::bg)
                .children(inner),
        )
        .child(
            div()
                .text_style(TextStyle::Callout)
                .when(mark == PhaseMark::Now, |text| {
                    text.font_weight(FontWeight::MEDIUM)
                })
                .text_color(match mark {
                    PhaseMark::Pending => theme.ink_subtle(),
                    PhaseMark::Now => theme.ink(),
                    _ => theme.ink_muted(),
                })
                .whitespace_nowrap()
                .child(title),
        )
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn flows_panel<V: ReportHost>(
    state: &RunViewState,
    chosen: Option<&FlowId>,
    theme: Theme,
    cx: &mut Context<V>,
) -> Panel {
    let mut tally = count(state.flows.len(), "flow", "flows");
    if let Some(duration) = state.duration() {
        tally = format!("{tally} · {}", brief(duration));
    }
    Panel::titled("Flows")
        .trailing(tally)
        .children(state.flows.iter().enumerate().flat_map(|(index, flow)| {
            let divider = (index > 0).then(|| HairlineDivider.into_any_element());
            let id = flow.id.clone();
            let line = flow_line(
                index,
                flow,
                state.name(&flow.id),
                Some(&flow.id) == chosen,
                theme,
            )
            .on_click(cx.listener(move |view: &mut V, _, _, cx| {
                view.choose_flow(id.clone(), cx);
            }))
            .when(index + 1 == state.flows.len(), panel_end)
            .into_any_element();
            divider.into_iter().chain(Some(line))
        }))
}

/// A flow of the run: its status, name and id, verdict and time.
fn flow_line(
    index: usize,
    flow: &ProgressFlow,
    name: Option<&str>,
    is_chosen: bool,
    theme: Theme,
) -> gpui::Stateful<Div> {
    let mut hovered = theme.raised();
    hovered.a *= 0.6;
    let background = if is_chosen {
        Some(theme.raised())
    } else if flow.is_live() {
        Some(wash(theme.running()))
    } else {
        None
    };
    let verdict: Vec<AnyElement> = if let Some(result) = &flow.result {
        vec![
            StatusBadge::new(result_title(result.status), result_tone(result.status))
                .into_any_element(),
            div()
                .code()
                .text_color(theme.ink_subtle())
                .child(brief_ms(result.duration_ms))
                .into_any_element(),
        ]
    } else {
        let title = if flow.is_stopped {
            "Stopped".to_owned()
        } else {
            flow.steps
                .last()
                .map_or_else(|| "Starting".to_owned(), |s| s.path.to_string())
        };
        vec![StatusBadge::new(title, flow_tone(flow)).into_any_element()]
    };
    div()
        .id(("flow-line", index))
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::SM)
        .cursor_pointer()
        .when_some(background, gpui::Styled::bg)
        .when(!is_chosen, |line| line.hover(move |line| line.bg(hovered)))
        .child(StatusDot::new(("flow-dot", index), flow_tone(flow)))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(Space::SM)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(name.map_or_else(|| flow.id.to_string(), str::to_owned)),
                )
                .when(name.is_some(), |line| {
                    line.child(
                        div()
                            .code()
                            .text_color(theme.ink_subtle())
                            .child(flow.id.to_string()),
                    )
                }),
        )
        .child(div().flex_1().min_w(Space::MD))
        .children(verdict)
}

/// The chosen flow's steps, a called flow's under the step that called it.
fn steps_panel(flow: &ProgressFlow, state: &RunViewState, theme: Theme) -> Panel {
    let title = state
        .name(&flow.id)
        .map_or_else(|| flow.id.to_string(), str::to_owned);
    let mut panel = Panel::titled(title).trailing(div().code().child(flow.id.to_string()));
    if let Some(error) = flow.result.as_ref().and_then(|r| r.error.as_ref()) {
        panel = panel
            .child(
                div()
                    .w_full()
                    .px(Space::LG)
                    .py(Space::SM)
                    .bg(wash(theme.fail()))
                    .text_style(TextStyle::Callout)
                    .text_color(theme.fail())
                    .child(SelectableText::new("flow-error", error.message.clone())),
            )
            .child(HairlineDivider);
    }
    // A step's path repeats in a called flow, so rows are told apart by position.
    panel.children(flow.steps.iter().enumerate().flat_map(|(index, step)| {
        let divider = (index > 0).then(|| HairlineDivider.into_any_element());
        let line = step_line(index, step, state, step.flow_id != flow.id, theme)
            .when(index + 1 == flow.steps.len(), panel_end)
            .into_any_element();
        divider.into_iter().chain(Some(line))
    }))
}

/// A step as it ran: its path, intent, action and selector, and its result.
#[allow(
    clippy::too_many_lines,
    reason = "one screen's layout, as its SwiftUI body"
)]
fn step_line(
    index: usize,
    step: &ProgressStep,
    state: &RunViewState,
    is_called: bool,
    theme: Theme,
) -> Div {
    let definition = state.definition(step);
    let background = match step.result.as_ref().map(|r| r.status) {
        None if !step.is_stopped => Some(wash(theme.running())),
        Some(StepStatus::Failed) => Some(wash(theme.fail())),
        _ => None,
    };
    let result: AnyElement = match &step.result {
        Some(result) => {
            let (glyph, color) = match result.status {
                StepStatus::Passed => (Icon::Check, theme.pass()),
                StepStatus::Failed => (Icon::X, theme.fail()),
                StepStatus::Skipped => (Icon::Minus, theme.ink_subtle()),
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(Space::SM)
                .child(
                    div()
                        .code()
                        .text_color(theme.ink_subtle())
                        .child(brief_ms(result.duration_ms)),
                )
                .child(glyph.image().size(px(15.)).color(color))
                .into_any_element()
        }
        None => StatusBadge::new(
            if step.is_stopped {
                "stopped"
            } else {
                "running"
            },
            step_tone(step),
        )
        .into_any_element(),
    };
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .pl(if is_called {
            Space::LG + Space::LG
        } else {
            Space::LG
        })
        .pr(Space::LG)
        .py(Space::SM)
        .when_some(background, gpui::Styled::bg)
        .child(
            div()
                .flex_none()
                .min_w(px(34.))
                .code()
                .text_color(theme.ink_subtle())
                .child(step.path.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .min_w_0()
                .child(div().text_color(theme.ink()).child(step.intent.clone()))
                .children(definition.map(|definition| {
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(
                            div()
                                .code()
                                .text_color(theme.glacier())
                                .child(definition.action.clone()),
                        )
                        .children(
                            definition
                                .selector
                                .clone()
                                .map(|selector| code_chip(selector, false, theme)),
                        )
                        .children(
                            definition
                                .detail
                                .clone()
                                .map(|detail| code_chip(detail, true, theme)),
                        )
                }))
                .children(
                    step.result
                        .as_ref()
                        .and_then(|r| r.error.as_ref())
                        .map(|error| {
                            div()
                                .text_style(TextStyle::Callout)
                                .text_color(theme.fail())
                                .child(SelectableText::new(
                                    ("step-error", index),
                                    error.message.clone(),
                                ))
                        }),
                ),
        )
        .child(div().flex_1().min_w(Space::MD))
        .child(result)
}

/// The files the session wrote as evidence (D30): its own, then the shown flow's.
fn evidence_panel(paths: &[&String], theme: Theme) -> Panel {
    // One text, so a selection can span lines.
    let text: Vec<&str> = paths.iter().map(|path| path.as_str()).collect();
    Panel::titled("Evidence")
        .trailing(count(paths.len(), "file", "files"))
        .child(
            div()
                .px(Space::LG)
                .py(Space::SM)
                .code_style(TextStyle::Caption)
                .line_height(TextStyle::Caption.line_height() + Space::XXS)
                .text_color(theme.ink_muted())
                .child(SelectableText::new("evidence-paths", text.join("\n"))),
        )
}

/// The session's log as a console: each line's level in its colour, then its message.
fn log_panel(lines: &[LogLine], theme: Theme) -> Panel {
    let (text, levels) = log_text(lines, theme);
    Panel::titled("›_ Log")
        .trailing(count(lines.len(), "line", "lines"))
        .child(
            div()
                .w_full()
                .px(Space::LG)
                .py(Space::SM)
                .bg(theme.canvas())
                .map(panel_end)
                .code_style(TextStyle::Caption)
                .line_height(TextStyle::Caption.line_height() + Space::XXS)
                .text_color(theme.ink_subtle())
                .child(SelectableText::new("log", text).highlights(levels)),
        )
}

/// The log as one text, so a selection can span lines, and where each level is in it.
fn log_text(lines: &[LogLine], theme: Theme) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut text = String::new();
    let mut levels = Vec::with_capacity(lines.len());
    for line in lines {
        if !text.is_empty() {
            text.push('\n');
        }
        let level = line.level.as_str();
        let color = crate::presentation::log_tone(line.level)
            .map_or_else(|| theme.ink_subtle(), |tone| tone.color(&theme));
        levels.push((
            text.len()..text.len() + level.len(),
            HighlightStyle::color(color),
        ));
        text.push_str(level);
        text.push_str("  ");
        text.push_str(&line.message);
    }
    (text, levels)
}

/// A failure in a panel: a red dot, what failed, and why.
pub fn failure_message(title: &str, text: &str, theme: Theme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(Space::SM)
        .child(div().pt(Space::XS).child(StatusDot::new(
            SharedString::from(format!("failure-{title}")),
            StatusTone::Fail,
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .child(
                    div()
                        .text_style(TextStyle::Headline)
                        .text_color(theme.ink())
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink_muted())
                        .child(SelectableText::new(
                            SharedString::from(format!("failure-text-{title}")),
                            text.to_owned(),
                        )),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crampet_design_system::Appearance;
    use crampet_engine::session_event::LogLevel;

    #[test]
    fn the_log_is_one_text_with_each_level_marked() {
        let line = |level, message: &str| LogLine {
            at: SystemTime::UNIX_EPOCH,
            level,
            message: message.to_owned(),
        };
        let (text, levels) = log_text(
            &[
                line(LogLevel::Info, "Booting"),
                line(LogLevel::Error, "No simulator"),
            ],
            Theme::new(Appearance::Light),
        );

        assert_eq!(text, "info  Booting\nerror  No simulator");
        let marked: Vec<&str> = levels
            .iter()
            .map(|(range, _)| &text[range.clone()])
            .collect();
        assert_eq!(marked, ["info", "error"]);
    }
}
