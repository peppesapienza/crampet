//! What the app remembers between launches: the appearance, the project windows that were open
//! and what each showed. One JSON file in the machine's store, so a scratch
//! `CRAMPET_STORE` gets its own.

use std::io;
use std::path::{Path, PathBuf};

use crampet_workspace::window::{Appearance, CheckoutReference, Route};
use serde::{Deserialize, Serialize};

const FILE: &str = "app.json";

/// A project window's own state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub route: Route,
    pub inspector: bool,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Contents {
    appearance: Option<Appearance>,
    /// The checkouts with a window open, in the order they opened: reopened at launch.
    open: Vec<CheckoutReference>,
    /// Kept after a window closes, so opening the project again finds it as it was.
    windows: Vec<Window>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Window {
    checkout: CheckoutReference,
    #[serde(flatten)]
    state: WindowState,
}

/// The file, read once and written at each change.
#[derive(Debug)]
pub struct Stored {
    file: PathBuf,
    contents: Contents,
}

impl Stored {
    /// What `store` holds; nothing when there's no file, or one that doesn't read, as defaults
    /// are better than an app that won't start over its window positions.
    pub fn load(store: &Path) -> Self {
        let file = store.join(FILE);
        let contents = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { file, contents }
    }

    /// The store this was loaded from.
    pub fn store(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new(""))
    }

    pub fn appearance(&self) -> Appearance {
        self.contents.appearance.unwrap_or(Appearance::STANDARD)
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        if self.contents.appearance != Some(appearance) {
            self.contents.appearance = Some(appearance);
            self.save();
        }
    }

    pub fn open_checkouts(&self) -> &[CheckoutReference] {
        &self.contents.open
    }

    pub fn opened(&mut self, checkout: &CheckoutReference) {
        if !self.contents.open.contains(checkout) {
            self.contents.open.push(checkout.clone());
            self.save();
        }
    }

    pub fn closed(&mut self, checkout: &CheckoutReference) {
        let before = self.contents.open.len();
        self.contents.open.retain(|open| open != checkout);
        if self.contents.open.len() != before {
            self.save();
        }
    }

    pub fn window(&self, checkout: &CheckoutReference) -> Option<WindowState> {
        self.contents
            .windows
            .iter()
            .find(|w| &w.checkout == checkout)
            .map(|w| w.state)
    }

    pub fn set_window(&mut self, checkout: &CheckoutReference, state: WindowState) {
        if self.window(checkout) == Some(state) {
            return;
        }
        self.contents.windows.retain(|w| &w.checkout != checkout);
        self.contents.windows.push(Window {
            checkout: checkout.clone(),
            state,
        });
        self.save();
    }

    /// A failure is reported and nothing else: what's lost is where the windows were.
    fn save(&self) {
        if let Err(error) = self.write() {
            tracing::warn!("couldn't save {}: {error}", self.file.display());
        }
    }

    /// Through a second file, so a quit part way leaves the old contents whole.
    fn write(&self) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let partial = self.file.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_vec_pretty(&self.contents)?)?;
        std::fs::rename(&partial, &self.file)
    }
}
