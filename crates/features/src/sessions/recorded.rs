//! `RecordedSessionView.swift`: a recorded session's run, replayed from its event log. Debug ▸
//! Open Session Log… (#39), kept for a log Engine doesn't list; listed sessions open in the
//! project window.

use std::path::Path;
use std::time::{Duration, SystemTime};

use gpui::prelude::*;
use gpui::{Context, SharedString, Task, Window, div};

use crampet_design_system::ActiveTheme;
use crampet_primitives::FlowId;
use crampet_workspace::sessions::RecordedSessionModel;

use super::report::{ReportHost, RunReport};
use crate::runtime::{self, drive};

pub struct RecordedSessionView {
    pub model: RecordedSessionModel,
    chosen: Option<FlowId>,
    /// When the gallery shows it: the replay as it ends, frozen at that time.
    now: Option<SystemTime>,
    _replay: Task<()>,
    _ticker: Task<()>,
}

impl std::fmt::Debug for RecordedSessionView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordedSessionView")
            .field("model", &self.model)
            .field("chosen", &self.chosen)
            .finish_non_exhaustive()
    }
}

impl RecordedSessionView {
    /// `location` is a session folder, or the `events.ndjson` in one. The replay starts here, as
    /// the view's `.task { await model.replay() }`.
    pub fn new(location: &Path, cx: &mut Context<Self>) -> Self {
        let mut model = RecordedSessionModel::new(location);
        let replay = model
            .begin_replay()
            .lens(|view: &mut Self| Some(&mut view.model));
        // A second a tick, for the clock and the running flow's time.
        let ticker = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticking = view.update(cx, |view, cx| {
                    cx.notify();
                    !view.model.run.state.phase().is_terminal()
                });
                if !matches!(ticking, Ok(true)) {
                    return;
                }
            }
        });
        Self {
            model,
            chosen: None,
            now: None,
            _replay: drive(replay, cx),
            _ticker: ticker,
        }
    }

    /// The whole log replayed at once, as the gallery shows it, read at `now`.
    pub fn replayed(location: &Path, now: SystemTime, cx: &mut Context<Self>) -> Self {
        let mut model = RecordedSessionModel::new(location);
        let replay = model.begin_replay();
        runtime::block_on(replay, &mut model, cx);
        Self {
            model,
            chosen: None,
            now: Some(now),
            _replay: Task::ready(()),
            _ticker: Task::ready(()),
        }
    }
}

impl ReportHost for RecordedSessionView {
    fn choose_flow(&mut self, flow: FlowId, cx: &mut Context<Self>) {
        self.chosen = Some(flow);
        cx.notify();
    }
}

impl Render for RecordedSessionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.model.name();
        window.set_window_title(&format!("{name} — Recorded Session"));
        let theme = cx.theme();
        let caption: SharedString = self.model.folder.display().to_string().into();
        let page = RunReport {
            run: &self.model.run,
            title: name.into(),
            caption: Some(caption),
            back: None,
            can_cancel: false,
            chosen: self.chosen.as_ref(),
            evidence: None,
            now: self.now.unwrap_or_else(SystemTime::now),
        }
        .render(cx);
        div().size_full().bg(theme.canvas()).child(page)
    }
}
