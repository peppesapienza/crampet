//! The recent projects, which a click opens.

use gpui::prelude::*;
use gpui::{Context, Div, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, ContentUnavailable, Radius, Space, TextStyle, Theme, TypeStyled,
};
use crampet_projects::KnownProject;
use crampet_workspace::welcome::known_project_name;

use super::{WelcomeView, headline};
use crate::presentation::abbreviating_with_tilde;

impl WelcomeView {
    pub(super) fn recents_panel(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let is_opening = self.opening.is_opening();
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            // A long path is cut short, rather than pushing the health panel off the window.
            .min_w_0()
            .h_full()
            .gap(Space::MD)
            .child(headline("Recent Projects", theme));
        if self.recents.projects.is_empty() {
            return panel.child(
                ContentUnavailable::new("No Recent Projects", Icon::Clock)
                    .description("Projects you open or set up show here."),
            );
        }
        let rows = self
            .recents
            .projects
            .iter()
            .enumerate()
            .map(|(index, project)| {
                let root = project.root.clone();
                recent_row(index, project, theme)
                    .when(!is_opening, |row| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(theme.raised()))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.open(root.clone(), cx)),
                            )
                    })
                    .into_any_element()
            });
        panel.child(
            div()
                .id("recent-projects")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .children(rows),
        )
    }
}

fn recent_row(index: usize, project: &KnownProject, theme: Theme) -> gpui::Stateful<Div> {
    div()
        .id(("recent-project", index))
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::MD)
        .py(Space::SM)
        .w_full()
        .rounded(Radius::CONTROL)
        .child(Icon::Package.image().size(px(16.)).color(theme.ink_muted()))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(Space::XXS)
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(known_project_name(project)),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(abbreviating_with_tilde(&project.root)),
                ),
        )
}
