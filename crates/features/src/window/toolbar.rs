//! The bars across the window (D83). The title bar is the window's own: on macOS it holds the
//! traffic lights, so the project, what a run takes and Run share one line with them. The status
//! bar holds what's true of the whole window: the checkout, the agent, and the panes' toggles.

use std::path::Path;

use gpui::prelude::*;
use gpui::{Context, Div, MouseButton, Window, div, px};

use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ContextMenu, ControlSize, Height, Icon, Key, KeyHint,
    MenuItem, MenuPill, Modifiers, PlatformText, Radius, Shortcut, Space, StatusDot, StatusTone,
    Stroke, TextStyle, Theme, Tooltip, TypeStyled,
};
use crampet_engine::sign_in::Credential;
use crampet_workspace::window::{AgentPage, Route};

use super::sidebar::checkout_menu;
use super::{Menu, ProjectWindow};
use crate::controls::chevron_right;
use crate::presentation::abbreviating_with_tilde;

/// What the traffic lights take of the title bar, where crampet-app puts them.
const TRAFFIC_LIGHTS: f32 = 76.;

impl ProjectWindow {
    pub(super) fn title_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let has_project = self.model.project().is_some();
        let holds_traffic_lights = cfg!(target_os = "macos") && !window.is_fullscreen();
        let run = Button::new("run", "Run")
            .kind(ButtonKind::Primary)
            .icon(Icon::PlayFilled)
            .trailing(KeyHint::shortcut(Shortcut::command('r')).on(theme.primary_action_ink()))
            .help("Run every flow in this environment on this device")
            .disabled(!has_project || self.model.run_setup.is_starting)
            .on_click(cx.listener(|window, _, _, cx| window.start_run(Vec::new(), cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(Space::XS)
            .w_full()
            .h(Height::TITLE_BAR)
            .pr(Space::SM)
            .bg(theme.sidebar())
            .border_b(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .child(drag_area("title-bar-start").map(|area| {
                if holds_traffic_lights {
                    area.w(px(TRAFFIC_LIGHTS))
                } else {
                    area.w(Space::SM)
                }
            }))
            .child(self.project_button(theme))
            .child(self.environment_picker(cx))
            .child(self.device_picker(cx))
            .child(self.recording_picker(cx))
            .child(drag_area("title-bar-middle").flex_1().min_w(Space::SM))
            .child(
                Button::new("toolbar-new-flow", "New Flow")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::Sparkles)
                    .help(format!(
                        "Author a flow from a journey in words ({})",
                        Shortcut::command('n').label()
                    ))
                    .disabled(!has_project)
                    .on_click(cx.listener(|window, _, _, cx| window.new_flow(cx))),
            )
            .child(run)
    }

    /// The window's checkout: the project switcher's place once Engine lists checkouts (#132).
    fn project_button(&self, theme: Theme) -> ContextMenu {
        let folder = self.model.checkout.folder.clone();
        let help = format!(
            "Show {} in {}",
            folder.display(),
            PlatformText::CURRENT.file_manager
        );
        let button = div()
            .id("project-name")
            .flex()
            .flex_none()
            .items_center()
            .h(px(26.))
            .px(Space::SM)
            .rounded(Radius::CONTROL)
            .text_style(TextStyle::Headline)
            .text_color(theme.ink())
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|name| name.bg(theme.raised()))
            .tooltip(Tooltip::text(help))
            .on_click(move |_, _, cx| cx.open_with_system(&folder))
            .child(self.model.checkout.name());
        ContextMenu::new(
            "project-menu",
            button,
            checkout_menu(&self.model.checkout.folder),
        )
    }

    pub(super) fn status_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let toggle = |id: &'static str, label: &'static str, icon: Icon, help: String| {
            Button::new(id, label)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .icon(icon)
                .icon_only()
                .help(help)
        };
        let folder = self.model.checkout.folder.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(Space::XS)
            .w_full()
            .h(Height::STATUS_BAR)
            .px(Space::XS)
            .bg(theme.sidebar())
            .border_t(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .text_style(TextStyle::Caption)
            .text_color(theme.ink_subtle())
            .whitespace_nowrap()
            .child(
                toggle(
                    "toggle-sidebar",
                    "Sidebar",
                    Icon::PanelLeft,
                    "Show or hide the sidebar".to_owned(),
                )
                .on_click(cx.listener(|window, _, _, cx| {
                    window.is_sidebar_hidden = !window.is_sidebar_hidden;
                    cx.notify();
                })),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(abbreviating_with_tilde(Path::new(&folder))),
            )
            .child(div().flex_1().min_w(Space::SM))
            .child(self.agent_status(theme, cx))
            .child(
                // Settings is the app's window, which crampet-app opens.
                toggle(
                    "settings",
                    "Settings",
                    Icon::Settings,
                    format!("Settings ({})", Shortcut::command(',').label()),
                )
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::OpenSettings), cx);
                }),
            )
            .child(
                toggle(
                    "toggle-inspector",
                    "Inspector",
                    Icon::PanelRight,
                    format!(
                        "Show or hide the inspector ({})",
                        inspector_shortcut().label()
                    ),
                )
                .on_click(cx.listener(|window, _, _, cx| {
                    window.model.toggle_inspector();
                    cx.notify();
                })),
            )
    }

    /// Whether the agent can work, and the way to its page.
    fn agent_status(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let credential = self
            .model
            .agents
            .state()
            .map(crampet_engine::sign_in::AgentSignIn::credential);
        let (tone, help) = match credential {
            Some(Credential::Missing) => (StatusTone::Attention, "Claude Code isn't signed in"),
            Some(_) => (StatusTone::Pass, "Claude Code is ready to author flows"),
            None => (StatusTone::Neutral, "Checking Claude Code's sign-in"),
        };
        div()
            .id("agent-status")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(20.))
            .px(Space::SM)
            .rounded(Radius::CONTROL)
            .cursor_pointer()
            .hover(|status| status.bg(theme.raised()).text_color(theme.ink()))
            .tooltip(Tooltip::text(help))
            .on_click(cx.listener(|window, _, _, cx| {
                window.model.agent_page = Some(AgentPage::ClaudeCode);
                window.set_route(Route::Agents, cx);
            }))
            .child(StatusDot::new("agent-status-dot", tone))
            .child("Claude Code")
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    /// `Env local ⌄`.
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

    /// `Recording On ⌄`: whether the runs this window starts record their screen (D81).
    fn recording_picker(&self, cx: &mut Context<Self>) -> MenuPill {
        let setup = &self.model.run_setup;
        let open = self.menu == Some(Menu::Recording);
        let mut items = Vec::new();
        if open {
            for (label, record) in [("On", true), ("Off", false)] {
                items.push(MenuItem::new(
                    label,
                    setup.record_screen == record,
                    cx.listener(move |window, _, _, cx| {
                        window.model.run_setup.record_screen = record;
                        window.menu = None;
                        cx.notify();
                    }),
                ));
            }
        }
        let value = if setup.record_screen { "On" } else { "Off" };
        MenuPill::new("recording", "Recording", value)
            .help("Whether a run records its screen for the replay; off uses less CPU")
            .open(open, items)
            .on_toggle(cx.listener(|window, _, _, cx| window.toggle_menu(Menu::Recording, cx)))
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

/// A stretch of the title bar that moves the window, as an OS's own does. Only macOS draws none
/// above this one (D77).
fn drag_area(id: &'static str) -> gpui::Stateful<Div> {
    let area = div().id(id).flex_none().h_full();
    if !cfg!(target_os = "macos") {
        return area;
    }
    area.on_mouse_down(MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

/// The way back from a page opened inside another, before its title: `Flows ›`.
pub(crate) fn back_link(
    id: &'static str,
    title: &'static str,
    help: &'static str,
    theme: Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(Space::SM)
        .child(
            div()
                .id(id)
                .text_style(TextStyle::Body)
                .text_color(theme.ink_subtle())
                .cursor_pointer()
                .hover(|link| link.text_color(theme.ink()))
                .tooltip(Tooltip::text(help))
                .on_click(on_click)
                .child(title),
        )
        .child(chevron_right(theme))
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
