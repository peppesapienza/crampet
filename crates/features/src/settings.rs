//! `SettingsView.swift`: the Settings window, the appearance (D57). How agents sign in is on
//! each project window's Agents screen (#197). The app stores the setting and applies it to every
//! window: the view emits the choice.

use gpui::prelude::*;
use gpui::{Context, EventEmitter, Window, div, px};

use crampet_design_system::{ActiveTheme, Form, FormRow, FormSection, SegmentedControl};
use crampet_workspace::window::Appearance;

pub const WIDTH: f32 = 560.;

#[derive(Debug)]
pub struct SettingsView {
    pub appearance: Appearance,
}

impl EventEmitter<Appearance> for SettingsView {}

impl SettingsView {
    pub fn new(appearance: Appearance) -> Self {
        Self { appearance }
    }
}

pub fn appearance_title(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::System => "System",
        Appearance::Light => "Light",
        Appearance::Dark => "Dark",
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let selected = Appearance::ALL
            .iter()
            .position(|a| *a == self.appearance)
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let picker = SegmentedControl::new("appearance", Appearance::ALL.map(appearance_title))
            .selected(selected)
            .on_select(move |index, _, cx| {
                let _ = view.update(cx, |settings, cx| {
                    settings.appearance = Appearance::ALL[index];
                    cx.emit(settings.appearance);
                    cx.notify();
                });
            });
        div().w(px(WIDTH)).child(
            Form::new()
                .child(FormSection::new().child(FormRow::new("Appearance", picker)))
                .child(FormSection::new().child(FormRow::text(
                    div().text_color(theme.ink_muted()).child(
                        "Agents and how they sign in are on the Agents screen of a project window.",
                    ),
                ))),
        )
    }
}
