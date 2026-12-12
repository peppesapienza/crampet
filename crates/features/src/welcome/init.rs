//! The set-up wizard: what was found in a folder, and which app to test.

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Task, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ControlSize, Radius, SelectableText, Space, Spinner,
    StatusBadge, StatusTone, TextStyle, Theme, TypeStyled, radio, sheet,
};
use crampet_primitives::CrampetError;
use crampet_projects::{AppTarget, ProjectDescriptor};
use crampet_workspace::step::Step;
use crampet_workspace::welcome::{InitPhase, InitProjectModel};

use super::{WelcomeView, headline};

const INIT_WIDTH: f32 = 520.;

impl WelcomeView {
    /// The init wizard for `folder`, inspecting it.
    pub fn set_up(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.initializing = Some(InitProjectModel::new(folder, self.initializer.clone()));
        self.inspect(cx);
    }

    pub(super) fn inspect(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.initializing.as_mut() else {
            return;
        };
        let step = model.begin_inspect().lens(Self::init_lens);
        self.init_task = self.run(step, cx);
        cx.notify();
    }

    pub(super) fn create(&mut self, cx: &mut Context<Self>) {
        let Some(create) = self
            .initializing
            .as_mut()
            .and_then(InitProjectModel::begin_create)
        else {
            return;
        };
        let step = Step::then(create, |view: &mut Self, created| {
            let checkout = view
                .initializing
                .as_mut()
                .and_then(|m| m.finish_create(created));
            if let Some(checkout) = checkout {
                view.initializing = None;
                view.opened = Some(checkout);
            }
        });
        self.init_task = self.run(step, cx);
        cx.notify();
    }

    pub(super) fn init_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.initializing.as_ref()?;
        let theme = cx.theme();
        let (name, folder, can_create) = (
            model.name(),
            model.folder.display().to_string(),
            model.can_create(),
        );
        let body = self.init_content(cx);
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::LG)
            .w(px(INIT_WIDTH))
            .p(Space::XL)
            .bg(theme.canvas())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .child(
                        div()
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink())
                            .child(format!("Set Up {name}")),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(folder),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .gap(Space::SM)
                    .child(div().flex_1())
                    .child(
                        Button::new("init-cancel", "Cancel")
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Large)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.initializing = None;
                                view.init_task = Task::ready(());
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("init-create", "Set Up Project")
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Large)
                            .disabled(!can_create)
                            .on_click(cx.listener(|view, _, _, cx| view.create(cx))),
                    ),
            );
        Some(sheet("init-project", content, theme))
    }

    fn init_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(model) = self.initializing.as_ref() else {
            return div().into_any_element();
        };
        if let Some(descriptor) = model.descriptor() {
            let mut detection = div()
                .flex()
                .flex_col()
                .gap(Space::LG)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().text_color(theme.ink_muted()).child("Found"))
                        .child(StatusBadge::new(
                            descriptor.kind.title(),
                            if model.unsupported().is_none() {
                                StatusTone::Pass
                            } else {
                                StatusTone::Fail
                            },
                        )),
                )
                .child(evidence(descriptor, theme));
            detection = match model.unsupported() {
                Some(unsupported) => {
                    detection.child(failure_label("unsupported", unsupported, theme))
                }
                None => detection.child(self.targets(descriptor.clone(), cx)),
            };
            if let Some(failure) = self
                .initializing
                .as_ref()
                .and_then(InitProjectModel::failure)
            {
                detection = detection.child(failure_label("init-failure", failure, theme));
            }
            detection.into_any_element()
        } else if let Some(failure) = model.failure() {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(Space::MD)
                .child(failure_label("inspect-failure", failure, theme))
                .child(
                    Button::new("init-try-again", "Try Again")
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Large)
                        .on_click(cx.listener(|view, _, _, cx| view.inspect(cx))),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(Space::MD)
                .child(Spinner::new().small())
                .child(div().text_color(theme.ink_muted()).child(
                    "Looking at the project. Xcode lists its schemes, which takes a few seconds.",
                ))
                .into_any_element()
        }
    }

    fn targets(&mut self, descriptor: ProjectDescriptor, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let Some(model) = self.initializing.as_ref() else {
            return div();
        };
        let is_creating = model.phase() == InitPhase::Creating;
        let title = if descriptor.targets.len() == 1 {
            "The app to test"
        } else {
            "Choose the app to test"
        };
        let options = descriptor
            .targets
            .into_iter()
            .enumerate()
            .map(|(index, target)| {
                let selected = model.selected_target.as_ref() == Some(&target);
                let label = target_title(&target);
                div()
                    .id(("init-target", index))
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .when(is_creating, |option| {
                        option.opacity(crampet_design_system::button::DISABLED_OPACITY)
                    })
                    .when(!is_creating, |option| {
                        option
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(model) = view.initializing.as_mut() {
                                    model.selected_target = Some(target.clone());
                                }
                                cx.notify();
                            }))
                    })
                    .child(radio(selected, theme))
                    // A long scheme or bundle id wraps inside the sheet.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme.ink())
                            .child(label),
                    )
            });
        div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .child(headline(title, theme))
            .children(options)
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(
                        "Writes .crampet/ with a new project id, the app and the newest iPhone \
                         simulator pinned. Commit it: the id names the project on every clone and \
                         CI runner.",
                    ),
            )
    }
}

fn evidence(descriptor: &ProjectDescriptor, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .p(Space::MD)
        .rounded(Radius::CONTROL)
        .bg(theme.surface())
        .children(descriptor.evidence.iter().enumerate().map(|(index, line)| {
            div()
                .code_style(TextStyle::Caption)
                .text_color(theme.ink_muted())
                .child(SelectableText::new(("init-evidence", index), line.clone()))
        }))
}

fn failure_label(name: &str, error: &CrampetError, theme: Theme) -> Div {
    let id = |part: &str| SharedString::from(format!("{name}-{part}"));
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .child(
            div()
                .flex()
                .gap(Space::SM)
                .text_color(theme.fail())
                .child(
                    Icon::TriangleAlert
                        .image()
                        .size(px(14.))
                        .color(theme.fail()),
                )
                .child(SelectableText::new(id("message"), error.message.clone())),
        )
        .children(error.hint.clone().map(|hint| {
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_muted())
                .child(SelectableText::new(id("hint"), hint))
        }))
}

/// `Scheme · bundle id · container`, as the wizard lists a target.
pub fn target_title(target: &AppTarget) -> String {
    match target {
        AppTarget::Ios(ios) => format!(
            "{} · {} · {}",
            ios.scheme,
            ios.bundle_id,
            ios.container.path()
        ),
    }
}
