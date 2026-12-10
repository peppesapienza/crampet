//! `ProjectToolbar.swift` and `RunSetupPickers.swift`: the unified toolbar, drawn flat. Breadcrumbs
//! in place of the title and Crampet's buttons without the system's glass (D56), then the
//! environment and device a run takes, and Run.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use crampet_design_system::Icon;
use crampet_design_system::TypeStyled;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Key, KeyHint, Modifiers, Shortcut, Space, TextStyle, Theme,
    Tooltip,
};
use crampet_workspace::window::Route;

use super::{Menu, ProjectWindow, TOOLBAR_HEIGHT};
use crate::controls::chevron_right;
use crate::presentation::{agent_page_title, route_title, session_title};
use crampet_design_system::{MenuItem, MenuPill};

impl ProjectWindow {
    pub(super) fn toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let has_project = self.model.project().is_some();
        let run = Button::new("run", "Run")
            .kind(ButtonKind::Primary)
            .icon(Icon::PlayFilled)
            .trailing(KeyHint::shortcut(Shortcut::command('r')))
            .help("Run every flow in this environment on this device")
            .disabled(!has_project || self.model.run_setup.is_starting)
            .on_click(cx.listener(|window, _, _, cx| window.start_run(Vec::new(), cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(Space::SM)
            .h(px(TOOLBAR_HEIGHT))
            .px(Space::SM)
            .child(self.breadcrumbs(theme, cx))
            // Without the title, nothing else pushes the actions to the trailing edge.
            .child(div().flex_1().min_w(Space::SM))
            .child(self.environment_picker(cx))
            .child(self.device_picker(cx))
            .child(
                Button::new("toolbar-new-flow", "New Flow")
                    .kind(ButtonKind::Secondary)
                    .icon(Icon::Sparkles)
                    .disabled(!has_project)
                    .help(format!(
                        "Author a flow from a journey in words ({})",
                        Shortcut::command('n').label()
                    ))
                    .on_click(cx.listener(|window, _, _, cx| window.new_flow(cx))),
            )
            .child(run)
            .child(
                Button::new("inspector", "Inspector")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::PanelRight)
                    .icon_only()
                    .help(format!(
                        "Show or hide the inspector ({})",
                        inspector_shortcut().label()
                    ))
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.model.toggle_inspector();
                        cx.notify();
                    })),
            )
    }

    fn breadcrumbs(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let route = self.model.route();
        let crumb = |text: String| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink())
                .child(text)
                .into_any_element()
        };
        let link = |id: &'static str, title: &'static str| {
            let subtle = theme.ink_subtle();
            let ink = theme.ink_muted();
            div()
                .id(id)
                .text_color(subtle)
                .cursor_pointer()
                .hover(move |link| link.text_color(ink))
                .child(title)
        };
        let opened_flow = (route == Route::Flows)
            .then_some(self.model.flows.as_ref())
            .flatten()
            .and_then(|flows| flows.opened_flow.as_ref().and_then(|id| flows.row(id)));
        let trail: Vec<AnyElement> = if let Some(flow) = opened_flow {
            // The way back from a flow, as the page has no back button.
            vec![
                link("crumb-flows", route_title(route))
                    .tooltip(Tooltip::text("Back to the flows (Esc)"))
                    .on_click(cx.listener(|window, _, _, cx| {
                        if let Some(flows) = &mut window.model.flows {
                            flows.opened_flow = None;
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
                chevron_right(theme).into_any_element(),
                crumb(flow.flow.name.clone()),
            ]
        } else if let (Route::Agents, Some(page)) = (route, self.model.agent_page) {
            vec![
                link("crumb-agents", route_title(route))
                    .tooltip(Tooltip::text("Back to the agents (Esc)"))
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.model.agent_page = None;
                        cx.notify();
                    }))
                    .into_any_element(),
                chevron_right(theme).into_any_element(),
                crumb(agent_page_title(page).to_owned()),
            ]
        } else if let Route::Session(id) = route {
            // A session is one of the project's runs, as the prototype's crumbs say.
            let title = self
                .model
                .sessions
                .sessions
                .iter()
                .find(|s| s.id == id)
                .map_or_else(|| "Session".to_owned(), session_title);
            vec![
                link("crumb-runs", route_title(Route::Runs))
                    .on_click(cx.listener(|window, _, _, cx| window.set_route(Route::Runs, cx)))
                    .into_any_element(),
                chevron_right(theme).into_any_element(),
                crumb(title),
            ]
        } else {
            vec![crumb(route_title(route).to_owned())]
        };
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .min_w_0()
            .px(Space::SM)
            .text_style(TextStyle::Body)
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                div()
                    .text_color(theme.ink_subtle())
                    .child(self.model.checkout.name()),
            )
            .child(chevron_right(theme))
            .children(trail)
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    /// `Env local ⌄`, as the prototype's.
    fn environment_picker(&self, cx: &mut Context<Self>) -> MenuPill {
        let setup = &self.model.run_setup;
        let value = setup
            .environment
            .clone()
            .unwrap_or_else(|| "none".to_owned());
        let open = self.menu == Some(Menu::Environment);
        let mut items = Vec::new();
        if open {
            items.push(MenuItem::new(
                "None",
                setup.environment.is_none(),
                cx.listener(|window, _, _, cx| {
                    window.model.run_setup.environment = None;
                    window.menu = None;
                    cx.notify();
                }),
            ));
            for (index, environment) in setup.environments.iter().enumerate() {
                let chosen = environment.clone();
                let item = MenuItem::new(
                    environment.clone(),
                    setup.environment.as_ref() == Some(environment),
                    cx.listener(move |window, _, _, cx| {
                        window.model.run_setup.environment = Some(chosen.clone());
                        window.menu = None;
                        cx.notify();
                    }),
                );
                items.push(if index == 0 { item.separated() } else { item });
            }
        }
        MenuPill::new("environment", "Env", value)
            .help("The environment a run takes its variables and secrets from")
            .open(open, items)
            .on_toggle(cx.listener(|window, _, _, cx| window.toggle_menu(Menu::Environment, cx)))
    }

    /// `Device iPhone 17 ⌄`. The first choice is the model `crampet.yaml` pins.
    fn device_picker(&self, cx: &mut Context<Self>) -> MenuPill {
        let setup = &self.model.run_setup;
        let open = self.menu == Some(Menu::Device);
        let mut items = Vec::new();
        if open {
            let pinned = setup.pinned_model.as_ref().map_or_else(
                || "From crampet.yaml".to_owned(),
                |model| format!("{model} (crampet.yaml)"),
            );
            items.push(MenuItem::new(
                pinned,
                setup.device.is_none(),
                cx.listener(|window, _, _, cx| {
                    window.model.run_setup.device = None;
                    window.menu = None;
                    cx.notify();
                }),
            ));
            for (index, device) in setup.devices.iter().enumerate() {
                let id = device.id.clone();
                let item = MenuItem::new(
                    format!("{} · {} {}", device.name, device.os_name, device.os_version),
                    setup.device.as_ref() == Some(&device.id),
                    cx.listener(move |window, _, _, cx| {
                        window.model.run_setup.device = Some(id.clone());
                        window.menu = None;
                        cx.notify();
                    }),
                );
                items.push(if index == 0 { item.separated() } else { item });
            }
        }
        let help = setup.devices_failure.as_ref().map_or_else(
            || "The simulator a run uses".to_owned(),
            |failure| failure.message.clone(),
        );
        MenuPill::new("device", "Device", setup.device_title().to_owned())
            .help(help)
            .open(open, items)
            .on_toggle(cx.listener(|window, _, _, cx| window.toggle_menu(Menu::Device, cx)))
    }
}

/// ⌥⌘I.
fn inspector_shortcut() -> Shortcut {
    Shortcut::new(
        Key::Character('i'),
        Modifiers {
            option: true,
            command: true,
            ..Modifiers::default()
        },
    )
}
