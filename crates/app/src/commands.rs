//! The app's commands in one place: their keys, the menu bar and what the palette lists.
//! `secondary` is ⌘ on macOS and Ctrl elsewhere.

use crampet_design_system::text_input::{Copy, Cut, Paste, SelectAll};
use crampet_features::author::Confirm;
use crampet_features::window::{
    Back, CancelSession, DefaultAction, NewFlow, NextEvent, PausePlayback, PlayFaster, PlaySlower,
    PreviousEvent, Run, SaveFlow, SelectNextFile, SelectPreviousFile, ToggleInspector,
    TogglePlayback, ToggleQuickLook, ToggleSidebar,
};
use crampet_features::{OpenCommandPalette, OpenSettings};
use gpui::{Action, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions};

actions!(
    crampet,
    [
        Quit,
        /// File ▸ Open Project… (⌘O).
        OpenProject,
        CloseWindow,
        Minimize,
        Zoom,
        Hide,
        HideOthers,
        ShowAll,
        /// Help ▸ Open Log File: the app's own log, in the OS's default app.
        OpenLogFile,
        /// Debug ▸ Open Session Log…, in debug builds.
        OpenSessionLog,
    ]
);

actions!(command_palette, [SelectPrevious, SelectNext, Dismiss]);

/// A key with ⌘ on macOS and Ctrl elsewhere: GPUI's `secondary-` only parses at run time.
macro_rules! secondary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// The key context of a window that shows Welcome.
pub const WELCOME: &str = "Welcome";
/// The key context of the command palette.
pub const PALETTE: &str = "CommandPalette";

const PROJECT: &str = "ProjectWindow";
const EVIDENCE: &str = "EvidenceFiles";
const REPLAY: &str = "Replay";

/// Every key the app binds; the text input binds its own (`text_input::bind_keys`).
pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = vec![
        KeyBinding::new(secondary!("n"), NewFlow, None),
        KeyBinding::new(secondary!("o"), OpenProject, None),
        KeyBinding::new(secondary!("s"), SaveFlow, None),
        KeyBinding::new(secondary!("w"), CloseWindow, None),
        KeyBinding::new(secondary!("r"), Run, None),
        KeyBinding::new(secondary!("."), CancelSession, None),
        KeyBinding::new(secondary!("alt-i"), ToggleInspector, None),
        KeyBinding::new(secondary!("k"), OpenCommandPalette, None),
        KeyBinding::new(secondary!(","), OpenSettings, None),
        KeyBinding::new(secondary!("q"), Quit, None),
        KeyBinding::new(secondary!("enter"), Confirm, None),
        KeyBinding::new("escape", Back, Some(PROJECT)),
        KeyBinding::new("enter", DefaultAction, Some(PROJECT)),
        KeyBinding::new("escape", Back, Some(WELCOME)),
        KeyBinding::new("enter", DefaultAction, Some(WELCOME)),
        KeyBinding::new("up", SelectPreviousFile, Some(EVIDENCE)),
        KeyBinding::new("down", SelectNextFile, Some(EVIDENCE)),
        KeyBinding::new("space", ToggleQuickLook, Some(EVIDENCE)),
        KeyBinding::new("left", PreviousEvent, Some(REPLAY)),
        KeyBinding::new("right", NextEvent, Some(REPLAY)),
        KeyBinding::new("space", TogglePlayback, Some(REPLAY)),
        KeyBinding::new("j", PlaySlower, Some(REPLAY)),
        KeyBinding::new("k", PausePlayback, Some(REPLAY)),
        KeyBinding::new("l", PlayFaster, Some(REPLAY)),
        // The palette's field has the focus, and its own up and down move the cursor.
        KeyBinding::new("up", SelectPrevious, Some("CommandPalette > TextInput")),
        KeyBinding::new("down", SelectNext, Some("CommandPalette > TextInput")),
        KeyBinding::new("escape", Dismiss, Some(PALETTE)),
    ];
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("ctrl-cmd-s", ToggleSidebar, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("cmd-alt-h", HideOthers, None),
            KeyBinding::new("cmd-m", Minimize, None),
        ]);
    } else {
        bindings.push(KeyBinding::new("ctrl-alt-s", ToggleSidebar, None));
    }
    bindings
}

/// The menu bar. GPUI draws one on macOS; elsewhere the keys and the palette do its work.
pub fn menus() -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu {
        name: name.into(),
        items,
        disabled: false,
    };
    let mut menus = vec![
        menu(
            "Crampet",
            vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Crampet", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Crampet", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("New Flow", NewFlow),
                MenuItem::action("Open Project…", OpenProject),
                MenuItem::action("Save Flow", SaveFlow),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::action("Toggle Inspector", ToggleInspector),
                MenuItem::separator(),
                MenuItem::action("Command Palette…", OpenCommandPalette),
            ],
        ),
        menu(
            "Run",
            vec![
                MenuItem::action("Run", Run),
                MenuItem::action("Cancel Session", CancelSession),
            ],
        ),
        menu("Help", vec![MenuItem::action("Open Log File", OpenLogFile)]),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ],
        ),
    ];
    if cfg!(debug_assertions) {
        menus.push(menu(
            "Debug",
            vec![MenuItem::action("Open Session Log…", OpenSessionLog)],
        ));
    }
    menus
}

/// A command as the palette lists it.
pub struct Command {
    pub title: &'static str,
    pub action: Box<dyn Action>,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Command").field(&self.title).finish()
    }
}

/// Every action in a menu that a person would look for by name (docs/09-macos-app.md): not the
/// text editing, nor the window's own buttons.
pub fn palette_commands() -> Vec<Command> {
    fn command(title: &'static str, action: impl Action) -> Command {
        Command {
            title,
            action: Box::new(action),
        }
    }
    let mut commands = vec![
        command("Run", Run),
        command("Cancel Session", CancelSession),
        command("New Flow", NewFlow),
        command("Save Flow", SaveFlow),
        command("Open Project…", OpenProject),
        command("Toggle Sidebar", ToggleSidebar),
        command("Toggle Inspector", ToggleInspector),
        command("Settings…", OpenSettings),
        command("Open Log File", OpenLogFile),
        command("Close Window", CloseWindow),
        command("Quit Crampet", Quit),
    ];
    if cfg!(debug_assertions) {
        commands.push(command("Open Session Log…", OpenSessionLog));
    }
    commands
}
