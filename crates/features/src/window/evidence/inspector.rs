//! The inspector beside the evidence tab: the chosen file and a preview of it.

use std::path::Path;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Pixels, SharedString, div, px};

use crampet_design_system::Icon;
use crampet_design_system::components::device_frame::aspect_ratio;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, DisclosureGroup, InspectorRow, InspectorSection, PlatformText,
    SelectableText, Space, Spinner, TextStyle, Theme, TypeStyled, copyable_value,
};
use crampet_workspace::evidence::{EvidenceItem, Mark, Preview};

use super::image::evidence_image;
use super::wireframe::{screen_size, tree_line, wireframe};
use crate::presentation::{byte_count, step_title};
use crate::window::{INSPECTOR_WIDTH, ProjectWindow};

/// The tallest the inspector's preview gets.
const PREVIEW_HEIGHT: f32 = 420.;

impl ProjectWindow {
    /// The chosen file in the inspector: its step, a preview fit for its kind, and what to do
    /// with it.
    pub(in crate::window) fn evidence_inspector(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let model = self.model.evidence()?;
        let mut section = InspectorSection::new("Evidence");
        let Some(item) = model.selected() else {
            return Some(
                section
                    .child(
                        div()
                            .text_color(theme.ink_subtle())
                            .child("Choose a file to preview it."),
                    )
                    .into_any_element(),
            );
        };
        let place: Vec<String> = [
            item.flow_id.as_ref().map(ToString::to_string),
            item.step.as_ref().map(step_title),
        ]
        .into_iter()
        .flatten()
        .collect();
        section = section.child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XXS)
                .children(
                    item.intent
                        .clone()
                        .map(|intent| div().text_color(theme.ink()).child(intent)),
                )
                .child(
                    div()
                        .code()
                        .text_color(theme.ink_subtle())
                        .child(place.join(" · ")),
                ),
        );
        let file = item.file.display().to_string();
        let copied = self.is_copied(&file);
        let value = file.clone();
        section = section
            .child(InspectorRow::new(
                "File",
                copyable_value(
                    "copy-evidence",
                    item.name().to_owned(),
                    file.clone(),
                    copied,
                    theme,
                    cx.listener(move |window, _, _, cx| window.copy(&value, cx)),
                ),
            ))
            .child(InspectorRow::new("Size", byte_count(item.bytes)));
        section = section.children(preview(model.preview(), item, theme));
        section = section.child(
            div()
                .flex()
                .gap(Space::SM)
                .child(
                    Button::new("quick-look", PlatformText::CURRENT.preview)
                        .kind(ButtonKind::Secondary)
                        .icon(Icon::Eye)
                        .on_click(cx.listener(|window, _, _, cx| {
                            if let Some(evidence) = window.model.evidence_mut() {
                                evidence.toggle_quick_look();
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("show-in-folder", PlatformText::CURRENT.show_in_file_manager)
                        .kind(ButtonKind::Secondary)
                        .icon(Icon::Folder)
                        .on_click(move |_, _, cx| cx.reveal_path(Path::new(&file))),
                ),
        );
        Some(section.into_any_element())
    }
}

fn preview(preview: Option<&Preview>, item: &EvidenceItem, theme: Theme) -> Vec<AnyElement> {
    match preview {
        Some(Preview::Snapshot(snapshot)) => {
            let mut elements = vec![
                div()
                    .flex()
                    .justify_center()
                    .child(wireframe(
                        snapshot,
                        fitted_width(aspect_ratio(Some(screen_size(snapshot)))),
                    ))
                    .into_any_element(),
            ];
            if let Some(marked) = snapshot.elements.iter().find(|e| e.mark.is_some()) {
                elements.push(
                    InspectorRow::new(
                        if marked.mark == Some(Mark::Matched) {
                            "Matched"
                        } else {
                            "Nearest"
                        },
                        div().code().child(marked.title.clone()),
                    )
                    .into_any_element(),
                );
            }
            elements.push(
                // Each file's own, so another snapshot's starts closed.
                DisclosureGroup::new(
                    SharedString::from(format!("elements-{}", item.path)),
                    format!("Elements ({})", snapshot.elements.len()),
                )
                .children(snapshot.elements.iter().map(|e| tree_line(e, theme)))
                .into_any_element(),
            );
            elements
        }
        Some(Preview::Screenshot(_)) => {
            vec![
                div()
                    .flex()
                    .justify_center()
                    .child(evidence_image(&item.file, fitted_width, theme))
                    .into_any_element(),
            ]
        }
        Some(Preview::Log(lines)) => vec![
            div()
                .id("log-preview")
                .h(px(260.))
                .overflow_y_scroll()
                .code_style(TextStyle::Caption)
                .text_color(theme.ink_muted())
                .child(SelectableText::new("log-preview-text", lines.join("\n")))
                .into_any_element(),
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme.ink_subtle())
                .child(format!("Its last {} lines, secrets redacted.", lines.len()))
                .into_any_element(),
        ],
        Some(Preview::File) => vec![
            div()
                .text_color(theme.ink_subtle())
                .child(format!(
                    "{} shows this file.",
                    PlatformText::CURRENT.preview
                ))
                .into_any_element(),
        ],
        Some(Preview::Failed(message)) => vec![
            div()
                .text_color(theme.fail())
                .child(SelectableText::new("preview-failure", message.clone()))
                .into_any_element(),
        ],
        None => vec![
            div()
                .h(px(40.))
                .child(Spinner::filling())
                .into_any_element(),
        ],
    }
}

/// The width at which a screen of `ratio` fits the inspector both ways. A wireframe and a shot
/// take their height from their width, so a `max_h` around them would only let them overflow.
fn fitted_width(ratio: f32) -> Pixels {
    px((INSPECTOR_WIDTH - 32.).min(PREVIEW_HEIGHT * ratio))
}
