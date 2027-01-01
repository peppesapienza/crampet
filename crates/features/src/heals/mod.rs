//! The Heal Inbox: the proposals waiting for a decision, the heals at work and the past ones
//! (docs/09-macos-app.md, Screens). A row opens the heal's page.

mod page;
mod presentation;
#[cfg(debug_assertions)]
pub(crate) mod preview;

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};

use crampet_design_system::{
    ActiveTheme, ContentUnavailable, HairlineDivider, Icon, Page, PageHeader, SectionLabel, Space,
    StatusBadge, Theme, TypeStyled, column, table_header, table_row,
};
use crampet_engine::HealSummary;
use crampet_workspace::heals::{HealGroup, HealsModel};
use crampet_workspace::window::Route;

use self::presentation::{class_title, outcome, outcome_title, outcome_tone};
use crate::author::presentation::dollars;
use crate::controls::footnote;
use crate::presentation::{age, route_icon, route_title};
use crate::window::ProjectWindow;

const STARTED: f32 = 72.;
const CLASS: f32 = 104.;
const RESULT: f32 = 128.;
const COST: f32 = 64.;

impl ProjectWindow {
    pub(crate) fn heals_screen(&mut self, now: SystemTime, cx: &mut Context<Self>) -> AnyElement {
        if self.model.heals.page().is_some() {
            return self.heal_page(now, cx);
        }
        let theme = cx.theme();
        let heals = &self.model.heals;
        let header = PageHeader::new(
            route_title(Route::HealInbox),
            "Repairs of failed flows. No flow changes until you accept one.",
        );
        let page = Page::new("heals")
            .flush()
            .header(header)
            .children(notices(heals, theme));
        if heals.heals.is_empty() {
            return page
                .child(
                    ContentUnavailable::new("No Proposals", route_icon(Route::HealInbox))
                        .description(
                            "When a run you start here fails, the proposed repairs appear here, \
                             with why the ones without a repair have none.",
                        ),
                )
                .into_any_element();
        }
        let mut table = div().flex().flex_col().w_full().child(
            table_header(theme)
                .child(column(STARTED).child("Started"))
                .child(div().flex_1().child("Flow"))
                .child(column(CLASS).child("Class"))
                .child(column(RESULT).child("Result"))
                .child(column(COST).text_right().child("Cost")),
        );
        let groups = [
            (HealGroup::ToReview, "To review"),
            (HealGroup::Working, "Working"),
            (HealGroup::Past, "Past"),
        ];
        let mut index = 0;
        for (group, title) in groups {
            let rows: Vec<&HealSummary> = heals
                .heals
                .iter()
                .filter(|heal| HealGroup::of(heal) == group)
                .collect();
            if rows.is_empty() {
                continue;
            }
            table = table.child(HairlineDivider).child(
                div()
                    .px(Space::LG)
                    .pt(Space::MD)
                    .pb(Space::XS)
                    .child(SectionLabel::new(title)),
            );
            for heal in rows {
                let id = heal.id;
                table =
                    table
                        .child(HairlineDivider)
                        .child(heal_row(index, heal, now, theme).on_click(cx.listener(
                            move |window, _, _, cx| {
                                window.model.heals.show(Some(id));
                                cx.notify();
                            },
                        )));
                index += 1;
            }
        }
        page.child(table.child(HairlineDivider)).into_any_element()
    }
}

/// Why the list is stale, and why the last run's failures weren't healed.
fn notices(heals: &HealsModel, theme: Theme) -> Vec<Div> {
    let failure = heals
        .failure
        .as_ref()
        .map(|error| format!("Can't list the heals: {}", error.message));
    let skipped = heals.skipped.as_ref().map(|error| {
        let hint = error.hint.as_ref().map(|hint| format!(" {hint}."));
        format!(
            "The last run's failures weren't healed: {}.{}",
            error.message.trim_end_matches('.'),
            hint.unwrap_or_default()
        )
    });
    [failure, skipped]
        .into_iter()
        .flatten()
        .map(|text| notice(text, theme).px(Space::LG).py(Space::SM))
        .collect()
}

/// A quiet line about the page, not an alert.
fn notice(text: String, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .child(
            Icon::TriangleAlert
                .image()
                .size(px(14.))
                .color(theme.ink_muted()),
        )
        .child(div().min_w_0().text_color(theme.ink_muted()).child(text))
}

fn heal_row(
    index: usize,
    heal: &HealSummary,
    now: SystemTime,
    theme: Theme,
) -> gpui::Stateful<Div> {
    let shown = outcome(heal);
    table_row(("heals-row", index), theme)
        .child(
            column(STARTED)
                .text_color(theme.ink_subtle())
                .child(age(heal.started_at, now)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XXS)
                .child(
                    div()
                        .code()
                        .truncate()
                        .text_color(theme.ink())
                        .child(heal.flow.to_string()),
                )
                .children(shown.summary().map(|text| footnote(text, theme))),
        )
        .child(
            column(CLASS)
                .text_color(theme.ink_muted())
                .child(heal.class.map_or("–", class_title)),
        )
        .child(column(RESULT).child(StatusBadge::new(outcome_title(shown), outcome_tone(shown))))
        .child(column(COST).text_right().child(dollars(heal.cost_usd)))
}
