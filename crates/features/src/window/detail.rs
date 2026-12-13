//! The route's screen once the checkout is
//! open. Native chrome, flat content (D56): the detail sits on the canvas.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Window, div};

use crampet_design_system::Icon;
use crampet_design_system::{ActiveTheme, Button, ButtonKind};
use crampet_workspace::window::{Route, WindowPhase};

use super::ProjectWindow;
use super::toolbar::back_link;
use crate::presentation::{route_icon, route_title};
use crate::sessions::report::{ReportEvidence, RunReport};
use crampet_design_system::{ContentUnavailable, Spinner};

impl ProjectWindow {
    pub(super) fn detail(
        &mut self,
        now: SystemTime,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let screen: AnyElement = match self.model.phase() {
            WindowPhase::Opening => Spinner::filling().into_any_element(),
            WindowPhase::Failed(error) => ContentUnavailable::new(
                format!("Can't Open {}", self.model.checkout.name()),
                Icon::TriangleAlert,
            )
            .description(error.message.clone())
            .action(
                Button::new("retry", "Try Again")
                    .kind(ButtonKind::Secondary)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.model.retry();
                        cx.notify();
                    })),
            )
            .into_any_element(),
            WindowPhase::Opened(_) => self.screen(now, window, cx),
        };
        div().size_full().bg(theme.canvas()).child(screen)
    }

    fn screen(
        &mut self,
        now: SystemTime,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.model.route() {
            Route::Overview => {
                ContentUnavailable::new(self.model.checkout.name(), route_icon(Route::Overview))
                    .description("Flows, recent pass rate and what needs your attention.")
                    .into_any_element()
            }
            Route::Author => self.author_screen(window, cx),
            Route::Flows => self.flows_screen(window, cx),
            Route::Runs => self.runs_screen(now, cx),
            Route::HealInbox => placeholder(Route::HealInbox, "Heal proposals waiting for review."),
            Route::Environments => placeholder(
                Route::Environments,
                "Each environment's variables and secrets, by name only.",
            ),
            Route::Agents => self.agents_screen(window, cx),
            Route::Session(_) => {
                let content = self
                    .evidence_tab(cx)
                    .or_else(|| self.replay_tab(window, cx));
                let replay = self.can_replay();
                let Some(session) = &self.session else {
                    return div().into_any_element();
                };
                let evidence = self.model.evidence().map(|evidence| ReportEvidence {
                    count: evidence.count(),
                    replay,
                    tab: self.model.session_tab,
                    content,
                });
                let back = back_link(
                    "crumb-runs",
                    "Runs",
                    "Back to the runs",
                    cx.theme(),
                    cx.listener(|window, _, _, cx| window.set_route(Route::Runs, cx)),
                );
                RunReport {
                    run: &session.run,
                    title: "Session".into(),
                    caption: None,
                    back: Some(back.into_any_element()),
                    can_cancel: self.model.can_cancel(),
                    chosen: session.chosen.as_ref(),
                    evidence,
                    now,
                }
                .render(cx)
                .into_any_element()
            }
        }
    }
}

/// A place whose screen isn't built yet.
pub fn placeholder(route: Route, message: &'static str) -> AnyElement {
    ContentUnavailable::new(route_title(route), route_icon(route))
        .description(message)
        .into_any_element()
}
