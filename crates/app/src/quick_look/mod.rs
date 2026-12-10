//! Evidence files in the OS's own preview (#317): the Quick Look panel on macOS, and the file's
//! default app on Linux and Windows (D78). `EvidenceModel::quick_look` says what's on show.

#[cfg(target_os = "macos")]
mod ffi;

use std::fmt;
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_workspace::evidence::EvidenceModel;
use gpui::App;

/// A way to look at a file without leaving Crampet, or the nearest the OS has.
pub trait FilePreview: fmt::Debug {
    /// Shows `file`, in place of what's shown.
    fn show(&mut self, file: &Path, cx: &App) -> Result<(), CrampetError>;

    fn close(&mut self);

    /// Whether the preview is still up: `false` once the user has closed it, and straight away
    /// where `show` hands the file to another app.
    fn is_open(&self) -> bool;
}

#[cfg(target_os = "macos")]
pub use ffi::Panel as SystemPreview;

#[cfg(not(target_os = "macos"))]
pub use DefaultApp as SystemPreview;

/// Opens a file in whatever the user has chosen for its type.
#[cfg(not(target_os = "macos"))]
#[derive(Debug, Default)]
pub struct DefaultApp;

#[cfg(not(target_os = "macos"))]
impl FilePreview for DefaultApp {
    fn show(&mut self, file: &Path, cx: &App) -> Result<(), CrampetError> {
        cx.open_with_system(file);
        Ok(())
    }

    fn close(&mut self) {}

    fn is_open(&self) -> bool {
        false
    }
}

impl FilePreview for Box<dyn FilePreview> {
    fn show(&mut self, file: &Path, cx: &App) -> Result<(), CrampetError> {
        (**self).show(file, cx)
    }

    fn close(&mut self) {
        (**self).close();
    }

    fn is_open(&self) -> bool {
        (**self).is_open()
    }
}

/// Keeps a preview in step with the evidence tab's model.
#[derive(Debug, Default)]
pub struct QuickLook<P = SystemPreview> {
    preview: P,
    shown: Option<PathBuf>,
}

impl<P: FilePreview> QuickLook<P> {
    pub fn new(preview: P) -> Self {
        Self {
            preview,
            shown: None,
        }
    }

    /// Opens, changes or closes the preview to match `evidence.quick_look`, and clears that once
    /// the preview isn't up any more; `None` when no session's evidence is on screen.
    ///
    /// A window calls this whenever the model changes, and when it becomes key again, which is
    /// how closing the panel reaches the model. It must be on the UI thread.
    pub fn follow(
        &mut self,
        evidence: Option<&mut EvidenceModel>,
        cx: &App,
    ) -> Result<(), CrampetError> {
        let Some(evidence) = evidence else {
            self.dismiss();
            return Ok(());
        };
        let Some(wanted) = evidence.quick_look.clone() else {
            self.dismiss();
            return Ok(());
        };
        if self.shown.as_ref() != Some(&wanted) {
            if let Err(error) = self.preview.show(&wanted, cx) {
                evidence.quick_look = None;
                self.dismiss();
                return Err(error);
            }
            self.shown = Some(wanted);
        }
        if !self.preview.is_open() {
            self.shown = None;
            evidence.quick_look = None;
        }
        Ok(())
    }

    fn dismiss(&mut self) {
        if self.shown.take().is_some() {
            self.preview.close();
        }
    }
}
