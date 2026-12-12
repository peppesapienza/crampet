//! The Files panel: every file of the session by flow, with its filters.

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, Entity, FontWeight, SharedString, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ContextMenu, HairlineDivider, Height, MenuItem, Panel, PlatformText, Space, StatusDot,
    StatusTone, Stroke, TabPicker, TextInput, TextStyle, Theme, TypeStyled, wash,
};
use crampet_workspace::evidence::{EvidenceGroup, EvidenceItem, EvidenceItemKind, EvidenceModel};
use crampet_workspace::runs::RunViewState;

use crate::presentation::{
    byte_count, evidence_kind_icon, evidence_kind_title, result_tone, step_title,
};
use crate::window::{ProjectWindow, SelectNextFile, SelectPreviousFile, ToggleQuickLook};

const KINDS: [EvidenceItemKind; 5] = [
    EvidenceItemKind::Snapshot,
    EvidenceItemKind::Screenshot,
    EvidenceItemKind::Log,
    EvidenceItemKind::CrashReport,
    EvidenceItemKind::Other,
];

impl ProjectWindow {
    /// Every file of the session, grouped by flow, with filters by kind and a search.
    pub(super) fn files_panel(
        &self,
        groups: &[EvidenceGroup],
        query: Entity<TextInput>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Panel {
        let Some(model) = self.model.evidence() else {
            return Panel::new();
        };
        let picker = kind_picker(model, cx);
        let mut panel = Panel::titled("Files")
            .flush()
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
        panel.child(self.group_list(model, groups, theme, cx))
    }

    /// The groups' lines, and under each one that's open, its files.
    fn group_list(
        &self,
        model: &EvidenceModel,
        groups: &[EvidenceGroup],
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let run = self.session.as_ref().map(|s| &s.run.state);
        let selection = model.selection.clone();
        let mut list = self.file_list(cx);
        for (index, group) in groups.iter().enumerate() {
            let folded = model.is_folded(group);
            let toggled = group.clone();
            list = list.child(
                group_line(index, group, group_name(group, run), folded, theme).on_click(
                    cx.listener(move |window, _, _, cx| {
                        if let Some(evidence) = window.model.evidence_mut() {
                            evidence.toggle(&toggled);
                        }
                        cx.notify();
                    }),
                ),
            );
            if !folded {
                for item in &group.items {
                    let selected = selection.as_ref() == Some(&item.path);
                    list = list
                        .child(HairlineDivider)
                        .child(file_entry(item, selected, theme, cx));
                }
            }
            if index + 1 < groups.len() {
                list = list.child(HairlineDivider);
            }
        }
        list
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
}

/// The filter by kind: all files, then each kind the session wrote.
fn kind_picker(model: &EvidenceModel, cx: &mut Context<ProjectWindow>) -> TabPicker {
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
    let view = cx.entity().downgrade();
    TabPicker::new("evidence-kind", titles)
        .selected(selected)
        .on_select(move |index, _, cx| {
            let kind = kinds.get(index).copied().flatten();
            let _ = view.update(cx, |window, cx| {
                if let Some(evidence) = window.model.evidence_mut() {
                    evidence.kind = kind;
                }
                cx.notify();
            });
        })
}

/// The group's flow by its name, or the session's own files.
fn group_name(group: &EvidenceGroup, run: Option<&RunViewState>) -> String {
    group.flow_id.as_ref().map_or_else(
        || "Session".to_owned(),
        |flow| {
            run.and_then(|run| run.name(flow))
                .map_or_else(|| flow.to_string(), str::to_owned)
        },
    )
}

/// A file's line, which a click chooses, with its context menu.
fn file_entry(
    item: &EvidenceItem,
    selected: bool,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> ContextMenu {
    let path = item.path.clone();
    let line = file_line(item, selected, theme).on_click(cx.listener(
        move |window, _, gpui_window, cx| {
            gpui_window.focus(&window.evidence_focus, cx);
            if let Some(evidence) = window.model.evidence_mut() {
                evidence.selection = Some(path.clone());
            }
            cx.notify();
        },
    ));
    ContextMenu::new(
        SharedString::from(format!("menu-{}", item.path)),
        line,
        file_menu(item, cx),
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
        .h(Height::ROW)
        .border_b(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .hover(move |line| line.bg(theme.raised()))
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
fn file_line(item: &EvidenceItem, selected: bool, theme: Theme) -> gpui::Stateful<Div> {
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
        .map(|line| {
            if selected {
                line.bg(wash(theme.glacier())).child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_l(px(2.))
                        .border_color(theme.glacier()),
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
