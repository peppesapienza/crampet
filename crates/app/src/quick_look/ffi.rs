//! The crate's only `unsafe` (D78): macOS's Quick Look panel. The panel takes what it shows from
//! the first responder in the key or main window's chain that agrees to control it, so a
//! responder of ours is linked in right after the window. GPUI's views don't need to know.
#![allow(unsafe_code, reason = "one of the FFI modules D78 allows `unsafe` in")]

use std::cell::RefCell;
use std::path::Path;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use gpui::App;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSResponder, NSWindow};
use objc2_foundation::{NSInteger, NSURL};
use objc2_quick_look_ui::{QLPreviewItem, QLPreviewPanel, QLPreviewPanelDataSource};

use super::FilePreview;

define_class!(
    // SAFETY: NSResponder may be subclassed, and `Controller` doesn't implement `Drop`.
    #[unsafe(super(NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Retained<NSURL>>>]
    #[derive(Debug)]
    struct Controller;

    // SAFETY: `NSObjectProtocol` asks nothing of an NSObject subclass.
    unsafe impl NSObjectProtocol for Controller {}

    /// `QLPreviewPanelController`, an informal protocol: the panel looks for these methods.
    impl Controller {
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts(&self, _panel: &QLPreviewPanel) -> bool {
            true
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin(&self, panel: &QLPreviewPanel) {
            // SAFETY: the panel doesn't retain its data source. `Panel` keeps this one alive,
            // and takes it back from the panel before dropping it.
            unsafe { panel.setDataSource(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end(&self, panel: &QLPreviewPanel) {
            // SAFETY: the panel allows having no data source.
            unsafe { panel.setDataSource(None) };
        }
    }

    // SAFETY: the two methods have the protocol's selectors and signatures.
    unsafe impl QLPreviewPanelDataSource for Controller {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _panel: Option<&QLPreviewPanel>) -> NSInteger {
            NSInteger::from(self.ivars().borrow().is_some())
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(
            &self,
            _panel: Option<&QLPreviewPanel>,
            _index: NSInteger,
        ) -> Option<Retained<ProtocolObject<dyn QLPreviewItem>>> {
            self.ivars()
                .borrow()
                .clone()
                .map(ProtocolObject::from_retained)
        }
    }
);

impl Controller {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(None));
        // SAFETY: NSResponder's `init` takes nothing and returns the initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The app's Quick Look panel. It stays on the UI thread: nothing here is `Send`.
#[derive(Debug, Default)]
pub struct Panel {
    controller: Option<Retained<Controller>>,
    /// The window whose responder chain the controller is in.
    host: Option<Retained<NSWindow>>,
}

impl Panel {
    /// Links the controller in after `window`, and out of the window it was in.
    fn attach(&mut self, controller: &Controller, window: Retained<NSWindow>) {
        if self.host.as_ref() == Some(&window) {
            return;
        }
        self.detach();
        // SAFETY: `nextResponder` isn't retained by its holder. The one read here is retained
        // while it's moved behind the controller, and the controller lives as long as it's
        // linked: `detach` runs before `Panel` lets go of it.
        unsafe {
            let next = window.nextResponder();
            controller.setNextResponder(next.as_deref());
            window.setNextResponder(Some(controller));
        }
        self.host = Some(window);
    }

    fn detach(&mut self) {
        let (Some(host), Some(controller)) = (self.host.take(), &self.controller) else {
            return;
        };
        // SAFETY: as in `attach`, putting back what followed the window.
        unsafe {
            let next = controller.nextResponder();
            host.setNextResponder(next.as_deref());
            controller.setNextResponder(None);
        }
    }

    /// The shared panel, if anything has made it yet.
    fn existing() -> Option<Retained<QLPreviewPanel>> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: both only need the main thread, which `mtm` proves.
        unsafe {
            if QLPreviewPanel::sharedPreviewPanelExists(mtm) {
                QLPreviewPanel::sharedPreviewPanel(mtm)
            } else {
                None
            }
        }
    }
}

impl FilePreview for Panel {
    fn show(&mut self, file: &Path, _cx: &App) -> Result<(), CrampetError> {
        let failed = |why: &str| {
            CrampetError::new(
                Code::Internal,
                format!("Couldn't show {} in Quick Look: {why}.", file.display()),
            )
        };
        let mtm = MainThreadMarker::new().ok_or_else(|| failed("not on the main thread"))?;
        let url = NSURL::from_file_path(file).ok_or_else(|| failed("it isn't an absolute path"))?;
        let app = NSApplication::sharedApplication(mtm);
        // The main window first: once the panel is open, it's the key one.
        let window = app
            .mainWindow()
            .or_else(|| app.keyWindow())
            .ok_or_else(|| failed("no window is open"))?;
        let controller = self
            .controller
            .get_or_insert_with(|| Controller::new(mtm))
            .clone();
        controller.ivars().replace(Some(url));
        self.attach(&controller, window);
        // SAFETY: on the main thread. `updateController` is for exactly this, a responder chain
        // that changed without AppKit noticing, and `reloadData` runs once the panel is ours.
        unsafe {
            let panel = QLPreviewPanel::sharedPreviewPanel(mtm)
                .ok_or_else(|| failed("macOS gave no panel"))?;
            panel.updateController();
            panel.makeKeyAndOrderFront(None);
            panel.reloadData();
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(panel) = Self::existing() {
            panel.orderOut(None);
        }
    }

    fn is_open(&self) -> bool {
        Self::existing().is_some_and(|panel| panel.isVisible())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.controller.is_none() {
            return;
        }
        self.close();
        self.detach();
        if let Some(panel) = Self::existing() {
            // SAFETY: on the main thread (`Panel` isn't `Send`). With the controller out of the
            // chain, the panel ends its control, which drops its unretained data source.
            unsafe { panel.updateController() };
        }
    }
}
