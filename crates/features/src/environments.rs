//! The Environments screen: which system services the project's simulator goes without (D84).
//! The environments' variables and secrets aren't shown yet.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::{
    ActiveTheme, ContentUnavailable, HairlineDivider, Page, PageHeader, Panel, SegmentedControl,
    Space, Theme,
};
use crampet_primitives::{Keyword, SystemService};
use crampet_projects::config::{Services, ServicesChange};
use crampet_workspace::window::{ConfigChange, Route};

use crate::controls::footnote;
use crate::presentation::{route_icon, route_title};
use crate::window::ProjectWindow;

impl ProjectWindow {
    pub(crate) fn environments_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let ios = self
            .model
            .project()
            .and_then(|p| p.config.device.ios.clone());
        let Some(ios) = ios else {
            return ContentUnavailable::new(
                route_title(Route::Environments),
                route_icon(Route::Environments),
            )
            .description("Set device.ios.model in crampet.yaml to choose a simulator.")
            .into_any_element();
        };
        let mut panel = Panel::titled("System services")
            .trailing("Saved to crampet.yaml, shared with your team and CI")
            .child(row(
                "Fast mode",
                "Turns every service off, except those you turn back on.",
                theme,
                switch("fast", ios.services.is_fast(), ServicesChange::FastMode, cx),
            ));
        for service in SystemService::ALL.iter().copied() {
            let change = move |on| ServicesChange::Set(vec![service], on);
            let is_on = ios.services.is_on(service);
            panel = panel.child(HairlineDivider).child(row(
                service.title(),
                service.needed_for(),
                theme,
                switch(service.as_str(), is_on, change, cx),
            ));
        }
        Page::new("environments")
            .readable()
            .header(PageHeader::new(
                "Environments",
                "The simulator this project's flows run on.",
            ))
            .child(footnote(summary(&ios.services, &ios.model), theme))
            .child(panel)
            .into_any_element()
    }
}

pub fn summary(services: &Services, model: &str) -> String {
    let what = match services.off().len() {
        0 => format!(
            "Every service is on, so flows run on your own {model} simulator. Turning some off \
             makes the first run after the simulator starts faster, and uses less memory."
        ),
        off => format!(
            "{off} off. Flows run on an {model} simulator Crampet makes for this; yours is never \
             changed. A flow that needs a service that's off fails."
        ),
    };
    format!("{what} Saving rewrites crampet.yaml in canonical form, without its comments.")
}

fn row(title: &'static str, detail: &'static str, theme: Theme, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::SM)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XXS)
                .child(div().text_color(theme.ink()).child(title))
                .child(footnote(detail, theme)),
        )
        .child(control)
}

fn switch(
    id: &'static str,
    is_on: bool,
    change: impl Fn(bool) -> ServicesChange + 'static,
    cx: &Context<ProjectWindow>,
) -> SegmentedControl {
    let view = cx.entity().downgrade();
    SegmentedControl::new(id, ["Off", "On"])
        .selected(usize::from(is_on))
        .on_select(move |index, _, cx| {
            let _ = view.update(cx, |window, cx| {
                window.change_config(ConfigChange::Services(change(index == 1)), cx);
            });
        })
}
