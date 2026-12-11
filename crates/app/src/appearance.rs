//! The appearance setting as the OS's own controls take it (D57, D77): the title bars, the menus
//! and the open panels. The screens' colours are the theme's.

use crampet_workspace::window::Appearance;
use gpui::App;

/// Sets `NSApp.appearance`, so the native chrome matches: `None` follows the system.
#[cfg(target_os = "macos")]
pub(crate) fn set_native(appearance: Appearance, cx: &mut App) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearance, NSApplication};
    use objc2_foundation::NSString;

    // AppKit tells the windows while it's being set, so it's set once GPUI is done updating.
    cx.spawn(async move |_| {
        // A test runs off the main thread, with no AppKit to tell.
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let name = match appearance {
            Appearance::System => None,
            Appearance::Light => Some("NSAppearanceNameAqua"),
            Appearance::Dark => Some("NSAppearanceNameDarkAqua"),
        };
        let native = name.and_then(|n| NSAppearance::appearanceNamed(&NSString::from_str(n)));
        NSApplication::sharedApplication(mtm).setAppearance(native.as_deref());
    })
    .detach();
}

/// Windows and Linux draw their title bars in the system's appearance.
#[cfg(not(target_os = "macos"))]
pub(crate) fn set_native(_: Appearance, _: &mut App) {}
