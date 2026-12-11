//! The words and key hints that differ by OS (D82), in one table per OS so each can be tested on
//! any. macOS's are the Swift app's.

use crate::components::key_hint::{Key, Modifiers, Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformText {
    /// The machine the app runs on, as a heading.
    pub this_computer: &'static str,
    /// The same, among others: "on every …".
    pub every_computer: &'static str,
    pub file_manager: &'static str,
    /// The button that shows a folder in the file manager.
    pub reveal_in_file_manager: &'static str,
    /// The same for a file, or in a menu.
    pub show_in_file_manager: &'static str,
    /// The credential store, as in "saved in …".
    pub key_store: &'static str,
    /// The same as a label of its own.
    pub key_store_name: &'static str,
    /// The command that previews a file: Quick Look, or where there's none, the default app (D81).
    pub preview: &'static str,
    keys: KeyStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyStyle {
    /// `⌥⌘I`.
    Symbols,
    /// `Ctrl+Alt+I`.
    Names,
}

impl PlatformText {
    pub const MACOS: Self = Self {
        this_computer: "This Mac",
        every_computer: "every Mac",
        file_manager: "Finder",
        reveal_in_file_manager: "Reveal in Finder",
        show_in_file_manager: "Show in Finder",
        key_store: "the Keychain",
        key_store_name: "Keychain",
        preview: "Quick Look",
        keys: KeyStyle::Symbols,
    };

    pub const LINUX: Self = Self {
        this_computer: "This Computer",
        every_computer: "every computer",
        file_manager: "Files",
        reveal_in_file_manager: "Show in Files",
        show_in_file_manager: "Show in Files",
        key_store: "the keyring",
        key_store_name: "keyring",
        preview: "Open",
        keys: KeyStyle::Names,
    };

    pub const WINDOWS: Self = Self {
        file_manager: "File Explorer",
        reveal_in_file_manager: "Show in File Explorer",
        show_in_file_manager: "Show in File Explorer",
        key_store: "Credential Manager",
        key_store_name: "Credential Manager",
        ..Self::LINUX
    };

    /// The table of the OS this was built for.
    pub const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MACOS
    } else if cfg!(target_os = "windows") {
        Self::WINDOWS
    } else {
        Self::LINUX
    };

    /// Whether a file has a preview of its own, apart from opening it.
    pub fn has_quick_look(self) -> bool {
        self.keys == KeyStyle::Symbols
    }

    /// A shortcut as this OS writes it. Off macOS the app binds Ctrl where it binds ⌘ there.
    pub fn shortcut(self, shortcut: Shortcut) -> String {
        let Modifiers {
            control,
            option,
            shift,
            command,
        } = shortcut.modifiers;
        match self.keys {
            // In the order macOS menus draw them.
            KeyStyle::Symbols => {
                let mut keys: String =
                    [(control, "⌃"), (option, "⌥"), (shift, "⇧"), (command, "⌘")]
                        .into_iter()
                        .filter_map(|(on, symbol)| on.then_some(symbol))
                        .collect();
                keys.push_str(&symbol(shortcut.key));
                keys
            }
            KeyStyle::Names => {
                let mut keys: Vec<String> = [
                    (control || command, "Ctrl"),
                    (option, "Alt"),
                    (shift, "Shift"),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, name)| name.to_owned())
                .collect();
                keys.push(name(shortcut.key));
                keys.join("+")
            }
        }
    }
}

fn symbol(key: Key) -> String {
    match key {
        Key::Return => "↩".into(),
        Key::Escape => "⎋".into(),
        Key::Delete => "⌫".into(),
        Key::DeleteForward => "⌦".into(),
        Key::Tab => "⇥".into(),
        Key::Space => "Space".into(),
        Key::UpArrow => "↑".into(),
        Key::DownArrow => "↓".into(),
        Key::LeftArrow => "←".into(),
        Key::RightArrow => "→".into(),
        Key::Home => "↖".into(),
        Key::End => "↘".into(),
        Key::PageUp => "⇞".into(),
        Key::PageDown => "⇟".into(),
        Key::Character(character) => character.to_uppercase().collect(),
    }
}

/// What a PC keyboard prints on the key; the arrows are the same as macOS's.
fn name(key: Key) -> String {
    match key {
        Key::Return => "Enter".into(),
        Key::Escape => "Esc".into(),
        Key::Delete => "Backspace".into(),
        Key::DeleteForward => "Delete".into(),
        Key::Tab => "Tab".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "Page Up".into(),
        Key::PageDown => "Page Down".into(),
        Key::Space
        | Key::UpArrow
        | Key::DownArrow
        | Key::LeftArrow
        | Key::RightArrow
        | Key::Character(_) => symbol(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND_OPTION: Modifiers = Modifiers {
        control: false,
        option: true,
        shift: false,
        command: true,
    };

    const ALL: Modifiers = Modifiers {
        control: true,
        option: true,
        shift: true,
        command: true,
    };

    /// The shortcuts the screens hint at, as `table` writes them.
    fn hints(table: PlatformText) -> [String; 7] {
        [
            Shortcut::command('k'),
            Shortcut::command('.'),
            Shortcut::command(','),
            Shortcut::new(
                Key::Return,
                Modifiers {
                    command: true,
                    ..Modifiers::default()
                },
            ),
            Shortcut::new(Key::Character('i'), COMMAND_OPTION),
            Shortcut::cancel_action(),
            Shortcut::new(Key::LeftArrow, Modifiers::default()),
        ]
        .map(|shortcut| table.shortcut(shortcut))
    }

    fn store_and_preview(table: PlatformText) -> ([&'static str; 3], bool) {
        let words = [table.key_store, table.key_store_name, table.preview];
        (words, table.has_quick_look())
    }

    fn words(table: PlatformText) -> [&'static str; 5] {
        [
            table.this_computer,
            table.every_computer,
            table.file_manager,
            table.reveal_in_file_manager,
            table.show_in_file_manager,
        ]
    }

    #[test]
    fn macos_reads_as_the_swift_app() {
        let table = PlatformText::MACOS;
        assert_eq!(
            words(table),
            [
                "This Mac",
                "every Mac",
                "Finder",
                "Reveal in Finder",
                "Show in Finder"
            ]
        );
        assert_eq!(hints(table), ["⌘K", "⌘.", "⌘,", "⌘↩", "⌥⌘I", "⎋", "←"]);
        assert_eq!(
            store_and_preview(table),
            (["the Keychain", "Keychain", "Quick Look"], true)
        );
        // Modifiers in the order macOS menus draw them.
        let all = Shortcut::new(Key::Character('r'), ALL);
        assert_eq!(table.shortcut(all), "⌃⌥⇧⌘R");
    }

    #[test]
    fn linux_names_files_and_ctrl() {
        let table = PlatformText::LINUX;
        assert_eq!(
            words(table),
            [
                "This Computer",
                "every computer",
                "Files",
                "Show in Files",
                "Show in Files"
            ]
        );
        assert_eq!(
            hints(table),
            [
                "Ctrl+K",
                "Ctrl+.",
                "Ctrl+,",
                "Ctrl+Enter",
                "Ctrl+Alt+I",
                "Esc",
                "←"
            ]
        );
        let all = Shortcut::new(Key::Character('r'), ALL);
        assert_eq!(table.shortcut(all), "Ctrl+Alt+Shift+R");
        assert_eq!(
            store_and_preview(table),
            (["the keyring", "keyring", "Open"], false)
        );
    }

    #[test]
    fn windows_names_file_explorer_and_ctrl() {
        let table = PlatformText::WINDOWS;
        assert_eq!(
            words(table),
            [
                "This Computer",
                "every computer",
                "File Explorer",
                "Show in File Explorer",
                "Show in File Explorer"
            ]
        );
        assert_eq!(hints(table), hints(PlatformText::LINUX));
        assert_eq!(
            store_and_preview(table),
            (["Credential Manager", "Credential Manager", "Open"], false)
        );
    }
}
