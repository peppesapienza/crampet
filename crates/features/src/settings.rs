//! The Settings window: the appearance (D57) and whether the simulator is kept ready between runs
//! (ADR-0019). How agents sign in is on each project window's Agents screen (#197). The app stores
//! the appearance and applies it to every window: the view emits the choice.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, EventEmitter, Window, div, px};

use crampet_design_system::{ActiveTheme, Form, FormRow, FormSection, SegmentedControl};
use crampet_workspace::settings::{SimulatorSetting, SimulatorSettingModel};
use crampet_workspace::window::Appearance;

use crate::runtime::drive;

pub const WIDTH: f32 = 560.;
pub const HEIGHT: f32 = 250.;

#[derive(Debug)]
pub struct SettingsView {
    pub appearance: Appearance,
    pub simulator: SimulatorSettingModel,
}

impl EventEmitter<Appearance> for SettingsView {}

impl SettingsView {
    pub fn new(
        appearance: Appearance,
        simulator: Arc<dyn SimulatorSetting>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut simulator = SimulatorSettingModel::new(simulator);
        let load = simulator.begin_load();
        drive(load.lens(|view: &mut Self| Some(&mut view.simulator)), cx).detach();
        Self {
            appearance,
            simulator,
        }
    }

    pub fn keep_simulator_ready(&mut self, keeps: bool, cx: &mut Context<Self>) {
        let save = self.simulator.begin_set(keeps);
        drive(save.lens(|view: &mut Self| Some(&mut view.simulator)), cx).detach();
        cx.notify();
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
        let view = cx.entity().downgrade();
        let simulator = SegmentedControl::new("keep-simulator-ready", ["Off", "On"])
            .selected(usize::from(self.simulator.keeps_ready))
            .on_select(move |index, _, cx| {
                let _ = view.update(cx, |settings, cx| {
                    settings.keep_simulator_ready(index == 1, cx);
                });
            });
        let footnote = match &self.simulator.failure {
            Some(failure) => div()
                .text_color(theme.fail())
                .child(failure.message.clone())
                .children(failure.hint.clone().map(|hint| div().child(hint))),
            None => div().child(
                "The next run in the app starts about 5 seconds sooner. Until then the simulator \
                 uses a few hundred MB; it's let go of after 10 idle minutes, when the project's \
                 window closes, or when another Crampet needs it.",
            ),
        };
        div().w(px(WIDTH)).child(
            Form::new()
                .child(FormSection::new().child(FormRow::new("Appearance", picker)))
                .child(
                    FormSection::new()
                        .child(FormRow::new(
                            "Keep the simulator ready between runs",
                            simulator,
                        ))
                        .footer(footnote),
                )
                .child(FormSection::new().child(FormRow::text(
                    div().text_color(theme.ink_muted()).child(
                        "Agents and how they sign in are on the Agents screen of a project window.",
                    ),
                ))),
        )
    }
}
