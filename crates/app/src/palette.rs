//! The command palette (⌘K): the menus' commands, found by typing (docs/09-macos-app.md). It
//! lists what the window could do when it opened, and hands the chosen one back to the window to
//! dispatch, so a command does the same thing from here as from its menu or its keys.

use crampet_design_system::{
    ActiveTheme, KeyHint, Radius, Space, Stroke, TextInput, TextInputEvent, TextStyle, TypeStyled,
    scrim, wash,
};
use gpui::prelude::*;
use gpui::{
    Action, App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton,
    OperatingSystem, SharedString, Subscription, Window, deferred, div, px,
};

use crate::commands::{Command, Dismiss, PALETTE, SelectNext, SelectPrevious};

/// Whose key labels the hints use.
const HOST: OperatingSystem = if cfg!(target_os = "macos") {
    OperatingSystem::Mac
} else if cfg!(target_os = "windows") {
    OperatingSystem::Windows
} else {
    OperatingSystem::Linux
};
const WIDTH: f32 = 520.;
const TOP: f32 = 96.;

#[derive(Debug)]
pub enum PaletteEvent {
    Chose(Box<dyn Action>),
    Dismissed,
}

pub struct CommandPalette {
    input: Entity<TextInput>,
    commands: Vec<(Command, Option<SharedString>)>,
    selected: usize,
    _typed: Subscription,
}

impl std::fmt::Debug for CommandPalette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandPalette")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

impl CommandPalette {
    /// Lists those of `commands` that `window` can act on from where its focus is now, so this
    /// comes before the palette takes the focus.
    pub fn new(commands: Vec<Command>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let commands = commands
            .into_iter()
            .filter(|c| window.is_action_available(c.action.as_ref(), cx))
            .map(|command| {
                let keys = window
                    .highest_precedence_binding_for_action(command.action.as_ref())
                    .map(|binding| {
                        binding
                            .keystrokes()
                            .iter()
                            .map(|k| k.display(HOST).to_string())
                            .collect::<Vec<_>>()
                            .join(" ")
                            .into()
                    });
                (command, keys)
            })
            .collect();
        let input = cx.new(|cx| TextInput::new(cx).placeholder("Search or run a command"));
        let typed = cx.subscribe(&input, |palette, _, event, cx| match event {
            TextInputEvent::Changed => {
                palette.selected = 0;
                cx.notify();
            }
            TextInputEvent::Submitted => palette.choose(palette.selected, cx),
        });
        Self {
            input,
            commands,
            selected: 0,
            _typed: typed,
        }
    }

    /// The titles shown: those holding every word typed, in the menus' order.
    pub fn matches(&self, cx: &App) -> Vec<&'static str> {
        self.matching(cx).map(|(c, _)| c.title).collect()
    }

    fn matching<'a>(
        &'a self,
        cx: &App,
    ) -> impl Iterator<Item = &'a (Command, Option<SharedString>)> {
        let words: Vec<String> = self
            .input
            .read(cx)
            .text()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.commands.iter().filter(move |(command, _)| {
            let title = command.title.to_lowercase();
            words.iter().all(|word| title.contains(word))
        })
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(action) = self
            .matching(cx)
            .nth(index)
            .map(|(c, _)| c.action.boxed_clone())
        else {
            return;
        };
        cx.emit(PaletteEvent::Chose(action));
    }

    fn move_selection(&mut self, offset: isize, cx: &mut Context<Self>) {
        let last = self.matching(cx).count().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(offset).min(last);
        cx.notify();
    }
}

impl Focusable for CommandPalette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for CommandPalette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let shown: Vec<(&'static str, Option<SharedString>)> = self
            .matching(cx)
            .map(|(c, keys)| (c.title, keys.clone()))
            .collect();
        let rows = shown.into_iter().enumerate().map(|(index, (title, keys))| {
            div()
                .id(("command", index))
                .flex()
                .items_center()
                .justify_between()
                .gap(Space::MD)
                .px(Space::MD)
                .py(Space::SM)
                .rounded(Radius::CONTROL)
                .cursor_pointer()
                .when(index == self.selected, |row| row.bg(wash(theme.glacier())))
                .text_color(theme.ink())
                .child(title)
                .children(keys.map(KeyHint::new))
                .on_click(cx.listener(move |palette, _, _, cx| palette.choose(index, cx)))
        });
        let rows: Vec<_> = rows.collect();
        let empty = rows.is_empty().then(|| {
            div()
                .px(Space::MD)
                .py(Space::SM)
                .text_color(theme.ink_subtle())
                .child("No command matches.")
        });
        let panel = div()
            .id("command-palette-panel")
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(Radius::SHEET)
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline_strong())
            .bg(theme.canvas())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().p(Space::SM).child(self.input.clone()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(Space::SM)
                    .pb(Space::SM)
                    .children(rows)
                    .children(empty),
            );
        deferred(
            div()
                .id("command-palette")
                .key_context(PALETTE)
                .on_action(cx.listener(|palette, _: &SelectPrevious, _, cx| {
                    palette.move_selection(-1, cx);
                }))
                .on_action(cx.listener(|palette, _: &SelectNext, _, cx| {
                    palette.move_selection(1, cx);
                }))
                .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(PaletteEvent::Dismissed)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Dismissed)),
                )
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(TOP))
                .bg(scrim(theme))
                .text_style(TextStyle::Body)
                .occlude()
                .child(panel),
        )
        .with_priority(2)
    }
}
