//! `KeyHint.swift`: a keyboard shortcut as a key cap, `KeyHint::new("⌘R")`, or
//! `KeyHint::shortcut(shortcut)` from the same [`Shortcut`] a command uses, so the hint can't drift
//! from the menu.

use gpui::prelude::*;
use gpui::{App, Hsla, SharedString, Window, div};

use crate::ActiveTheme;
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};

/// A key, as `SwiftUI`'s `KeyEquivalent`s the app uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Return,
    Escape,
    Delete,
    DeleteForward,
    Tab,
    Space,
    UpArrow,
    DownArrow,
    LeftArrow,
    RightArrow,
    Home,
    End,
    PageUp,
    PageDown,
    Character(char),
}

impl Key {
    pub fn symbol(self) -> String {
        match self {
            Self::Return => "↩".into(),
            Self::Escape => "⎋".into(),
            Self::Delete => "⌫".into(),
            Self::DeleteForward => "⌦".into(),
            Self::Tab => "⇥".into(),
            Self::Space => "Space".into(),
            Self::UpArrow => "↑".into(),
            Self::DownArrow => "↓".into(),
            Self::LeftArrow => "←".into(),
            Self::RightArrow => "→".into(),
            Self::Home => "↖".into(),
            Self::End => "↘".into(),
            Self::PageUp => "⇞".into(),
            Self::PageDown => "⇟".into(),
            Self::Character(character) => character.to_uppercase().collect(),
        }
    }
}

/// A shortcut: a key and its modifiers, as `SwiftUI`'s `KeyboardShortcut`.
// One flag per modifier key, as `SwiftUI`'s `EventModifiers` has.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl Shortcut {
    pub fn new(key: Key, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    /// ⌘ and a character, the most common.
    pub fn command(character: char) -> Self {
        Self::new(
            Key::Character(character),
            Modifiers {
                command: true,
                ..Modifiers::default()
            },
        )
    }

    /// `SwiftUI`'s `.cancelAction`: Escape.
    pub fn cancel_action() -> Self {
        Self::new(Key::Escape, Modifiers::default())
    }

    /// Modifiers in the order macOS menus draw them, ⌃ ⌥ ⇧ ⌘, then the key.
    pub fn symbols(self) -> String {
        let Modifiers {
            control,
            option,
            shift,
            command,
        } = self.modifiers;
        let mut symbols: String = [(control, "⌃"), (option, "⌥"), (shift, "⇧"), (command, "⌘")]
            .into_iter()
            .filter_map(|(on, symbol)| on.then_some(symbol))
            .collect();
        symbols.push_str(&self.key.symbol());
        symbols
    }
}

/// `SwiftUI`'s hierarchical styles, relative to the ink a key cap sits on, so a cap inside a primary
/// button takes the button's ink. These are macOS's label opacities (secondary, quaternary,
/// quinary); the gallery is where they're checked against the Swift previews.
const SECONDARY: f32 = 0.5;
const QUATERNARY: f32 = 0.1;
const QUINARY: f32 = 0.05;

#[derive(Debug, IntoElement)]
pub struct KeyHint {
    keys: SharedString,
    ink: Option<Hsla>,
}

impl KeyHint {
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            ink: None,
        }
    }

    pub fn shortcut(shortcut: Shortcut) -> Self {
        Self::new(shortcut.symbols())
    }

    /// The ink of what the cap sits on (a primary button's); the theme's ink by default.
    #[must_use]
    pub fn on(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }
}

impl RenderOnce for KeyHint {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = self.ink.unwrap_or_else(|| cx.theme().ink());
        // A second hairline under the cap makes its bottom edge thicker, as a key cap's is.
        div()
            .flex_none()
            .px(Space::XS)
            .rounded(Radius::BADGE)
            .border(Stroke::HAIRLINE)
            .border_b(Stroke::HAIRLINE * 2.)
            .border_color(ink.opacity(QUATERNARY))
            .bg(ink.opacity(QUINARY))
            .text_style(TextStyle::Caption)
            .text_color(ink.opacity(SECONDARY))
            .child(self.keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_modifiers_in_the_menus_order() {
        let all = Modifiers {
            control: true,
            option: true,
            shift: true,
            command: true,
        };
        assert_eq!(Shortcut::new(Key::Character('r'), all).symbols(), "⌃⌥⇧⌘R");
        assert_eq!(Shortcut::command('k').symbols(), "⌘K");
        assert_eq!(Shortcut::cancel_action().symbols(), "⎋");
        assert_eq!(
            Shortcut::new(Key::LeftArrow, Modifiers::default()).symbols(),
            "←"
        );
    }
}
