//! `EvidenceTab.swift`, `EvidenceInspector.swift` and `SnapshotComparisonView.swift`: a session's
//! evidence (D26, D30). Where each flow that didn't pass stopped, then every file the run wrote,
//! grouped by flow; the inspector previews the chosen one.
//!
//! Quick Look, Open, Show in Finder and the context menu are the platform's: crampet-app opens
//! `EvidenceModel::quick_look` and the files (#311's report).

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, Div, FontWeight, Image, ImageFormat, ObjectFit, Pixels,
    SharedString, div, img, px,
};

use crampet_design_system::Icon;
use crampet_design_system::components::device_frame::aspect_ratio;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, DisclosureGroup, Emphasis, HairlineDivider, InspectorRow,
    InspectorSection, PageHeader, Panel, PlatformText, Radius, Rect, SnapshotWireframe, Space,
    StatusDot, StatusTone, Stroke, TabPicker, TextStyle, Theme, TypeStyled, WireframeBox,
    panel_end, wash,
};
use crampet_primitives::{Keyword, Role};
use crampet_workspace::evidence::{
    Comparison, EvidenceGroup, EvidenceItem, EvidenceItemKind, EvidencePhase, Mark, Preview,
    PreviewElement, SnapshotPreview, Stop,
};
use crampet_workspace::runs::RunViewState;

use super::{ProjectWindow, SelectNextFile, SelectPreviousFile, ToggleQuickLook};
use crate::presentation::{
    byte_count, evidence_kind_icon, evidence_kind_title, likeness_title, relative, result_tone,
    step_title,
};
use crate::sessions::report::failure_message;
use crampet_design_system::{
    ContextMenu, MenuItem, SelectableText, Spinner, Tooltip, code_chip, copyable_value, sheet,
};

/// The tallest the inspector's preview gets.
const PREVIEW_HEIGHT: f32 = 420.;

const KINDS: [EvidenceItemKind; 5] = [
    EvidenceItemKind::Snapshot,
    EvidenceItemKind::Screenshot,
    EvidenceItemKind::Log,
    EvidenceItemKind::CrashReport,
    EvidenceItemKind::Other,
];

impl ProjectWindow {
    /// The Evidence tab's content, while it shows.
    pub(super) fn evidence_tab(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.model.session_tab != crampet_workspace::window::SessionTab::Evidence {
            return None;
        }
        let query = self.input(super::inputs::Field::EvidenceQuery, cx);
        let theme = cx.theme();
        let session = self.session.as_ref()?;
        let run = &session.run.state;
        let model = self.model.evidence()?;
        let mut content: Vec<AnyElement> = Vec::new();
        match model.phase() {
            EvidencePhase::Loading => content.push(
                div()
                    .h(px(80.))
                    .child(Spinner::filling())
                    .into_any_element(),
            ),
            EvidencePhase::Failed(error) => content.push(
                Panel::new()
                    .child(failure_message(
                        "Can't Read the Evidence",
                        &error.message,
                        theme,
                    ))
                    .into_any_element(),
            ),
            EvidencePhase::Loaded => {
                if run.running().is_some() && !run.phase().is_terminal() {
                    content.push(
                        div()
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_subtle())
                            .child("A flow's files are written when it finishes.")
                            .into_any_element(),
                    );
                }
                for (index, stop) in model.stops().iter().enumerate() {
                    content.push(stop_panel(index, stop, run, theme, cx).into_any_element());
                }
                let groups = model.groups(run);
                content.push(
                    self.files_panel(&groups, query, theme, cx)
                        .into_any_element(),
                );
            }
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(Space::LG)
                .children(content)
                .into_any_element(),
        )
    }

    /// Every file of the session, grouped by flow, with filters by kind and a search.
    #[allow(
        clippy::too_many_lines,
        reason = "one panel's layout, as its SwiftUI body"
    )]
    fn files_panel(
        &self,
        groups: &[EvidenceGroup],
        query: gpui::Entity<crampet_design_system::TextInput>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Panel {
        let Some(model) = self.model.evidence() else {
            return Panel::new();
        };
        let run = self.session.as_ref().map(|s| &s.run.state);
        let mut kinds: Vec<Option<EvidenceItemKind>> = vec![None];
        let mut titles = vec![format!("All {}", model.count())];
        for kind in KINDS {
            let count = model.count_of(kind);
            if count > 0 {
                kinds.push(Some(kind));
                titles.push(format!("{} {count}", evidence_kind_title(kind)));
            }
        }
        let selected = kinds.iter().position(|k| *k == model.kind).unwrap_or(0);
        let picker = TabPicker::new("evidence-kind", titles)
            .selected(selected)
            .on_select({
                let view = cx.entity().downgrade();
                move |index, _, cx| {
                    let kind = kinds.get(index).copied().flatten();
                    let _ = view.update(cx, |window, cx| {
                        if let Some(evidence) = window.model.evidence_mut() {
                            evidence.kind = kind;
                        }
                        cx.notify();
                    });
                }
            });
        let mut panel = Panel::titled("Files")
            .trailing(file_tally(model.count(), model.bytes()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::MD)
                    .px(Space::LG)
                    .py(Space::SM)
                    .child(picker)
                    .child(div().flex_1().min_w(Space::MD))
                    .child(div().w(px(220.)).child(query)),
            )
            .child(HairlineDivider);
        if groups.is_empty() {
            panel = panel.child(
                div()
                    .p(Space::LG)
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(if model.count() == 0 {
                        "The session hasn't written any evidence yet."
                    } else {
                        "No file matches."
                    }),
            );
        }
        let selection = model.selection.clone();
        let mut list = self.file_list(cx);
        for (index, group) in groups.iter().enumerate() {
            let folded = model.is_folded(group);
            let name = group.flow_id.as_ref().map_or_else(
                || "Session".to_owned(),
                |flow| {
                    run.and_then(|run| run.name(flow))
                        .map_or_else(|| flow.to_string(), str::to_owned)
                },
            );
            let toggled = group.clone();
            let is_last_group = index + 1 == groups.len();
            list = list.child(
                group_line(index, group, name, folded, theme)
                    .when(
                        is_last_group && (folded || group.items.is_empty()),
                        panel_end,
                    )
                    .on_click(cx.listener(move |window, _, _, cx| {
                        if let Some(evidence) = window.model.evidence_mut() {
                            evidence.toggle(&toggled);
                        }
                        cx.notify();
                    })),
            );
            if !folded {
                for (position, item) in group.items.iter().enumerate() {
                    let path = item.path.clone();
                    let selected = selection.as_ref() == Some(&item.path);
                    let is_last = is_last_group && position + 1 == group.items.len();
                    let line = file_line(item, selected, is_last, theme).on_click(cx.listener(
                        move |window, _, gpui_window, cx| {
                            gpui_window.focus(&window.evidence_focus, cx);
                            if let Some(evidence) = window.model.evidence_mut() {
                                evidence.selection = Some(path.clone());
                            }
                            cx.notify();
                        },
                    ));
                    list = list.child(HairlineDivider).child(ContextMenu::new(
                        SharedString::from(format!("menu-{}", item.path)),
                        line,
                        file_menu(item, cx),
                    ));
                }
            }
            if index + 1 < groups.len() {
                list = list.child(HairlineDivider);
            }
        }
        panel.child(list)
    }

    /// The files' rows, with a focus of their own, so the arrows and Space type as usual in the
    /// search field above.
    fn file_list(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .key_context("EvidenceFiles")
            .track_focus(&self.evidence_focus)
            .on_action(
                cx.listener(|window, _: &SelectPreviousFile, _, cx| window.select_file(-1, cx)),
            )
            .on_action(cx.listener(|window, _: &SelectNextFile, _, cx| window.select_file(1, cx)))
            .on_action(cx.listener(|window, _: &ToggleQuickLook, _, cx| {
                if let Some(evidence) = window.model.evidence_mut() {
                    evidence.toggle_quick_look();
                }
                cx.notify();
            }))
    }

    /// The chosen file in the inspector: its step, a preview fit for its kind, and what to do
    /// with it.
    pub(super) fn evidence_inspector(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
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

    /// Where a flow stopped beside the same step in its last green run.
    pub(super) fn comparison_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let comparison = self.model.evidence()?.comparison.as_ref()?;
        let name = self
            .session
            .as_ref()
            .and_then(|s| s.run.state.name(&comparison.flow_id))
            .map_or_else(|| comparison.flow_id.to_string(), str::to_owned);
        let content = comparison_view(comparison, &name, SystemTime::now(), theme).child(
            div().flex().justify_end().child(
                Button::new("comparison-done", "Done")
                    .kind(ButtonKind::Primary)
                    .on_click(cx.listener(|window, _, _, cx| {
                        if let Some(evidence) = window.model.evidence_mut() {
                            evidence.comparison = None;
                        }
                        cx.notify();
                    })),
            ),
        );
        Some(sheet("comparison", content, theme))
    }
}

/// Where a flow stopped: its screen, the step and its error, what the screen held nearest to what
/// the step looked for, and the last run that passed it.
#[allow(
    clippy::too_many_lines,
    reason = "one screen's layout, as its SwiftUI body"
)]
fn stop_panel(
    index: usize,
    stop: &Stop,
    run: &RunViewState,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Panel {
    let name = run
        .name(&stop.flow_id)
        .map_or_else(|| stop.flow_id.to_string(), str::to_owned);
    let compare = stop.can_compare().then(|| {
        let stop = stop.clone();
        Button::new(("compare", index), "Compare with Last Green")
            .kind(ButtonKind::Ghost)
            .icon(Icon::Columns2)
            .help("Show this screen beside the same step's in the last run that passed")
            .on_click(cx.listener(move |window, _, _, cx| {
                let (Some(session), Some(evidence)) =
                    (&window.session, window.model.evidence_mut())
                else {
                    return;
                };
                let compare = evidence
                    .begin_compare(&stop, &session.run.state)
                    .lens(super::evidence_lens);
                window.run(compare, cx).detach();
                cx.notify();
            }))
    });
    let screenshot = stop.screenshot.as_ref().map(|shot| {
        let item = shot.clone();
        div()
            .id(("stop-screenshot", index))
            .flex_none()
            .cursor_pointer()
            .tooltip(Tooltip::text(format!(
                "{} {}",
                PlatformText::CURRENT.preview,
                shot.name()
            )))
            .on_click(cx.listener(move |window, _, _, cx| {
                if let Some(evidence) = window.model.evidence_mut() {
                    evidence.reveal(&item);
                    evidence.toggle_quick_look();
                }
                cx.notify();
            }))
            .child(evidence_image(&shot.file, |_| px(150.), theme))
    });
    let mut details = div().flex().flex_col().gap(Space::MD).flex_1().min_w_0();
    if let Some(definition) = &stop.definition {
        details = details.child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .child(
                    div()
                        .text_style(TextStyle::Headline)
                        .text_color(theme.ink())
                        .child(definition.intent.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(
                            div()
                                .code()
                                .text_color(theme.glacier())
                                .child(definition.action.clone()),
                        )
                        .children(
                            definition
                                .selector
                                .clone()
                                .map(|s| code_chip(s, false, theme)),
                        )
                        .children(definition.detail.clone().map(|d| code_chip(d, true, theme))),
                ),
        );
    }
    if let Some(error) = &stop.error {
        details = details.child(
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.fail())
                .child(SelectableText::new("stop-error", error.message.clone())),
        );
    }
    if !stop.nearest.is_empty() {
        details = details.child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.ink_subtle())
                        .child("Nearest Elements"),
                )
                .children(stop.nearest.iter().map(|candidate| {
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .px(Space::SM)
                        .py(Space::XS)
                        .rounded(Radius::CONTROL)
                        .bg(theme.canvas())
                        .child(
                            div()
                                .code()
                                .text_color(theme.ink())
                                .child(candidate.title.clone()),
                        )
                        .child(div().flex_1().min_w(Space::SM))
                        .child(
                            div()
                                .text_style(TextStyle::Caption)
                                .text_color(theme.ink_subtle())
                                .child(
                                    candidate
                                        .likenesses
                                        .iter()
                                        .map(|l| likeness_title(*l))
                                        .collect::<Vec<_>>()
                                        .join(" · "),
                                ),
                        )
                })),
        );
    }
    details = details.child(
        div()
            .text_style(TextStyle::Callout)
            .text_color(theme.ink_subtle())
            .child(match &stop.last_green {
                Some(green) => format!(
                    "Last passed {}",
                    relative(green.finished_at, SystemTime::now(), false)
                ),
                None => "No earlier run passed this flow, so there's nothing to compare with."
                    .to_owned(),
            }),
    );
    Panel::titled(format!("⊗ Where It Stopped · {name}"))
        .trailing(
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .children(
                    stop.step
                        .as_ref()
                        .map(|step| div().code().child(step.to_string())),
                )
                .children(compare),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(Space::LG)
                .p(Space::LG)
                .children(screenshot)
                .child(details),
        )
}

/// A flow's group: its status, name and folder, how much it holds; clicking folds it.
fn group_line(
    index: usize,
    group: &EvidenceGroup,
    name: String,
    folded: bool,
    theme: Theme,
) -> gpui::Stateful<Div> {
    div()
        .id(("evidence-group", index))
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::SM)
        .bg(theme.raised())
        .whitespace_nowrap()
        .cursor_pointer()
        .child(
            div()
                .w(px(10.))
                .text_style(TextStyle::Caption)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink_subtle())
                .child(
                    if folded {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    }
                    .image()
                    .size(px(10.))
                    .color(theme.ink_subtle()),
                ),
        )
        .child(StatusDot::new(
            ("evidence-group-dot", index),
            group.status.map_or(StatusTone::Neutral, result_tone),
        ))
        .child(div().text_color(theme.ink()).child(name))
        .when(!group.id.is_empty(), |line| {
            line.child(
                div()
                    .code()
                    .text_color(theme.ink_subtle())
                    .child(group.id.clone()),
            )
        })
        .child(div().flex_1().min_w(Space::MD))
        .child(
            div()
                .code()
                .text_color(theme.ink_subtle())
                .child(file_tally(group.items.len(), group.bytes())),
        )
}

/// What a secondary click on a file offers.
fn file_menu(item: &EvidenceItem, cx: &mut Context<ProjectWindow>) -> Vec<MenuItem> {
    let (path, file) = (item.path.clone(), item.file.clone());
    let look = cx.listener(move |window, _, _, cx| {
        if let Some(evidence) = window.model.evidence_mut() {
            evidence.selection = Some(path.clone());
            evidence.quick_look = Some(file.clone());
        }
        cx.notify();
    });
    let (opened, revealed) = (item.file.clone(), item.file.clone());
    let copied = item.file.display().to_string();
    // Without Quick Look, previewing a file is opening it: one item for both.
    let quick_look = PlatformText::CURRENT
        .has_quick_look()
        .then(|| MenuItem::action(PlatformText::CURRENT.preview, Icon::Eye, look));
    let rest = [
        MenuItem::action("Open", Icon::SquareArrowOutUpRight, move |_, _, cx| {
            cx.open_with_system(&opened);
        }),
        MenuItem::action(
            PlatformText::CURRENT.show_in_file_manager,
            Icon::Folder,
            move |_, _, cx| {
                cx.reveal_path(&revealed);
            },
        ),
        MenuItem::action("Copy Path", Icon::Copy, move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }),
    ];
    quick_look.into_iter().chain(rest).collect()
}

/// A file: its kind, step and intent, its name and size.
fn file_line(
    item: &EvidenceItem,
    selected: bool,
    ends_panel: bool,
    theme: Theme,
) -> gpui::Stateful<Div> {
    let mut hovered = theme.raised();
    hovered.a *= 0.6;
    div()
        .id(SharedString::from(item.path.clone()))
        .relative()
        .flex()
        .items_center()
        .gap(Space::MD)
        .pl(Space::XXL)
        .pr(Space::LG)
        .py(Space::SM)
        .whitespace_nowrap()
        .cursor_pointer()
        .when(ends_panel, panel_end)
        .map(|line| {
            if selected {
                // A border, so the bar follows the corner when the row ends the panel.
                line.bg(wash(theme.glacier())).child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_l(px(2.))
                        .border_color(theme.glacier())
                        .when(ends_panel, panel_end),
                )
            } else {
                line.hover(move |line| line.bg(hovered))
            }
        })
        .child(
            div().flex_none().w(px(16.)).child(
                evidence_kind_icon(item.kind)
                    .image()
                    .size(px(14.))
                    .color(if item.is_divergence {
                        theme.fail()
                    } else {
                        theme.ink_subtle()
                    }),
            ),
        )
        .child(
            div()
                .flex_none()
                .w(px(64.))
                .overflow_hidden()
                .code()
                .text_color(theme.ink_muted())
                .child(
                    item.step
                        .as_ref()
                        .map_or_else(|| "—".to_owned(), step_title),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_color(theme.ink())
                .child(item.intent.clone().unwrap_or_else(|| {
                    if item.flow_id.is_none() {
                        item.name().to_owned()
                    } else {
                        String::new()
                    }
                })),
        )
        .child(
            div()
                .code()
                .text_color(theme.ink_subtle())
                .child(item.name().to_owned()),
        )
        .child(
            div()
                .flex_none()
                .w(px(64.))
                .code()
                .text_color(theme.ink_subtle())
                .text_right()
                .child(byte_count(item.bytes)),
        )
}

/// `3 files · 1.2 MB`.
fn file_tally(count: usize, bytes: u64) -> String {
    format!(
        "{count} {} · {}",
        if count == 1 { "file" } else { "files" },
        byte_count(bytes)
    )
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
    px((super::INSPECTOR_WIDTH - 32.).min(PREVIEW_HEIGHT * ratio))
}

/// The boxes the wireframe draws: elements with a name, a mark or a surface of their own, so the
/// layout reads without every container's outline.
#[allow(
    clippy::cast_possible_truncation,
    reason = "points on a screen, far inside f32"
)]
pub fn wireframe(snapshot: &SnapshotPreview, width: Pixels) -> SnapshotWireframe {
    let boxes = snapshot
        .elements
        .iter()
        .filter_map(|element| {
            let is_surface = matches!(element.role, Role::Alert | Role::Sheet);
            if element.name.is_none() && element.mark.is_none() && !is_surface {
                return None;
            }
            let frame = Rect::new(
                element.frame.x as f32,
                element.frame.y as f32,
                element.frame.width as f32,
                element.frame.height as f32,
            );
            let label = if is_surface {
                None
            } else if element.is_key {
                element.name.as_deref()
            } else {
                Some(element.title.as_str())
            };
            let mut shape =
                WireframeBox::new(element.id.clone(), frame, label).emphasis(match element.mark {
                    Some(Mark::Matched) => Emphasis::Matched,
                    Some(Mark::Nearest) => Emphasis::Nearest,
                    None => Emphasis::Plain,
                });
            if let (false, Some(name)) = (is_surface, &element.name) {
                shape = shape.short_label(&format!("\"{name}\""));
            }
            if is_surface {
                shape = shape.surface();
            }
            Some(shape)
        })
        .collect();
    SnapshotWireframe::new(screen_size(snapshot), boxes, width)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "points on a screen, far inside f32"
)]
fn screen_size(snapshot: &SnapshotPreview) -> gpui::Size<f32> {
    gpui::size(snapshot.screen.width as f32, snapshot.screen.height as f32)
}

/// The tree's line for an element: indented, its role in the accent, its mark's colour behind.
#[allow(clippy::cast_precision_loss, reason = "a tree's depth")]
fn tree_line(element: &PreviewElement, theme: Theme) -> Div {
    let background = match element.mark {
        Some(Mark::Matched) => Some(wash(theme.glacier())),
        Some(Mark::Nearest) => Some(wash(theme.attention())),
        None => None,
    };
    div()
        .flex()
        .gap(Space::XS)
        .pl(Space::MD * element.depth as f32 + Space::XS)
        .pr(Space::XS)
        .rounded(Radius::BADGE)
        .code_style(TextStyle::Caption)
        .whitespace_nowrap()
        .overflow_hidden()
        .when_some(background, gpui::Styled::bg)
        .child(
            div()
                .text_color(theme.glacier())
                .child(element.role.as_str()),
        )
        .children(
            element
                .name
                .as_ref()
                .map(|name| div().text_color(theme.ink()).child(format!("\"{name}\""))),
        )
        .children(
            element
                .identifier
                .as_ref()
                .filter(|id| element.name.as_ref() != Some(*id))
                .map(|id| div().text_color(theme.ink_subtle()).child(format!("#{id}"))),
        )
}

/// A screenshot from the session's folder, in the shape of the glass; a raised stand-in while it
/// doesn't read.
fn evidence_image(file: &Path, width: impl FnOnce(f32) -> Pixels, theme: Theme) -> Div {
    let bytes = std::fs::read(file).ok();
    let size = bytes.as_deref().and_then(image_size);
    let ratio = size.map_or(
        crampet_design_system::components::device_frame::DEFAULT_ASPECT_RATIO,
        |(w, h)| w / h,
    );
    let width = width(ratio);
    let radius = width * crampet_design_system::components::device_frame::CORNER_RADIUS_SHARE;
    let frame = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width / ratio)
        .rounded(radius)
        .overflow_hidden()
        .bg(theme.raised());
    let Some(bytes) = bytes.filter(|_| size.is_some()) else {
        return frame;
    };
    let format = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    frame
        .child(
            img(Arc::new(Image::from_bytes(format, bytes)))
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong()),
        )
}

/// A PNG's or a JPEG's size in pixels, from its header.
#[allow(
    clippy::cast_precision_loss,
    reason = "an image's pixels, far inside f32"
)]
pub fn image_size(bytes: &[u8]) -> Option<(f32, f32)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) && bytes.len() >= 24 {
        let read = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        return Some((read(16) as f32, read(20) as f32));
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xFF {
            return None;
        }
        let marker = bytes[at + 1];
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        // The start-of-frame markers, save the ones that aren't (DHT, JPG, DAC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let height = u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]);
            let width = u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]);
            return Some((f32::from(width), f32::from(height)));
        }
        at += 2 + length;
    }
    None
}

/// The comparison's content: the green screen, the failing one, and what changed.
pub fn comparison_view(comparison: &Comparison, name: &str, now: SystemTime, theme: Theme) -> Div {
    let (removed, added) = comparison.changes();
    let screen = |preview: &SnapshotPreview, caption: String| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(Space::SM)
            .child(wireframe(preview, px(200.)))
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(caption),
            )
    };
    let mut changes = div().flex().flex_col().gap(Space::SM).child(
        div()
            .text_style(TextStyle::Headline)
            .child(SelectableText::new("what-changed", "What Changed")),
    );
    if removed.is_empty() && added.is_empty() {
        changes = changes.child(
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child(SelectableText::new(
                    "no-changes",
                    "The same elements, by role and name.",
                )),
        );
    }
    changes = changes
        .children(removed.iter().enumerate().map(|(index, e)| {
            div()
                .code()
                .text_color(theme.fail())
                .child(SelectableText::new(
                    ("removed", index),
                    format!("− {}", e.title),
                ))
        }))
        .children(added.iter().enumerate().map(|(index, e)| {
            div()
                .code()
                .text_color(theme.pass())
                .child(SelectableText::new(
                    ("added", index),
                    format!("+ {}", e.title),
                ))
        }));
    div()
        .flex()
        .flex_col()
        .gap(Space::LG)
        .min_w(px(760.))
        .min_h(px(520.))
        .p(Space::XL)
        .bg(theme.canvas())
        .child(PageHeader::new(
            format!("{name} · {}", comparison.step),
            "This run against the last one that passed the flow",
        ))
        .child(
            div()
                .flex()
                .items_start()
                .gap(Space::XL)
                .child(screen(
                    &comparison.green,
                    format!(
                        "Passed {}",
                        relative(comparison.last_green.finished_at, now, false)
                    ),
                ))
                .child(screen(&comparison.failing, "Stopped here".to_owned()))
                .child(div().flex_1().child(Panel::new().child(changes))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_png_and_a_jpeg_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1179u32.to_be_bytes());
        png.extend_from_slice(&2556u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((1179., 2556.)));
        let jpeg = std::fs::read(
            crampet_workspace::sessions::SessionReplay::fixture_folder("fixture-flows")
                .join("frames/001.jpg"),
        )
        .unwrap();
        let (width, height) = image_size(&jpeg).unwrap();
        assert!(width > 0. && height > width, "{width}x{height}");
        assert_eq!(image_size(b"not an image"), None);
    }
}
