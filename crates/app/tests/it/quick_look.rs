//! `QuickLook` over a preview with no panel: what `EvidenceModel::quick_look` makes it do.

use crate::engine_support;
use crate::support;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crampet_app::quick_look::{FilePreview, QuickLook};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_workspace::evidence::EvidenceModel;
use engine_support::runs::Setup;
use gpui::{App, TestAppContext};
use support::Harness;

#[derive(Debug, Default)]
struct Screen {
    /// Every `show` and `close`, in order.
    calls: Vec<Option<PathBuf>>,
    open: bool,
    /// The preview hands files to another app, and never stays open.
    hands_over: bool,
    fails: bool,
}

#[derive(Debug, Clone, Default)]
struct Fake(Rc<RefCell<Screen>>);

impl FilePreview for Fake {
    fn show(&mut self, file: &Path, _cx: &App) -> Result<(), CrampetError> {
        let mut screen = self.0.borrow_mut();
        if screen.fails {
            return Err(CrampetError::new(Code::Internal, "no window"));
        }
        screen.calls.push(Some(file.to_path_buf()));
        screen.open = !screen.hands_over;
        Ok(())
    }

    fn close(&mut self) {
        let mut screen = self.0.borrow_mut();
        screen.calls.push(None);
        screen.open = false;
    }

    fn is_open(&self) -> bool {
        self.0.borrow().open
    }
}

fn evidence() -> (Harness, EvidenceModel) {
    let harness = Harness::new(Setup::default());
    let model = EvidenceModel::new(SessionId::new(), harness.services.clone());
    (harness, model)
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(name)
}

#[gpui::test]
fn the_models_file_is_what_the_preview_shows(cx: &mut TestAppContext) {
    // Given a model with no file to show
    let (_harness, mut model) = evidence();
    let fake = Fake::default();
    let mut quick_look = QuickLook::new(fake.clone());
    let mut follow = |model: &mut EvidenceModel| {
        cx.update(|cx| quick_look.follow(Some(model), cx)).unwrap();
    };
    follow(&mut model);
    assert_eq!(fake.0.borrow().calls.len(), 0);

    // When it asks for one file, then another, then none, changing twice each time
    for wanted in [Some(file("a.png")), Some(file("b.log")), None] {
        model.quick_look = wanted;
        follow(&mut model);
        follow(&mut model);
    }

    // Then each is shown once and the preview closed once
    assert_eq!(
        fake.0.borrow().calls,
        [Some(file("a.png")), Some(file("b.log")), None]
    );
}

#[gpui::test]
fn closing_the_preview_clears_the_model(cx: &mut TestAppContext) {
    // Given a file on show
    let (_harness, mut model) = evidence();
    let fake = Fake::default();
    let mut quick_look = QuickLook::new(fake.clone());
    model.quick_look = Some(file("a.png"));
    cx.update(|cx| quick_look.follow(Some(&mut model), cx))
        .unwrap();
    assert_eq!(model.quick_look, Some(file("a.png")));

    // When the user presses Escape in the panel
    // The user presses Escape in the panel.
    fake.0.borrow_mut().open = false;
    cx.update(|cx| quick_look.follow(Some(&mut model), cx))
        .unwrap();

    // Then the model forgets the file
    assert_eq!(model.quick_look, None);
    assert_eq!(fake.0.borrow().calls, [Some(file("a.png"))]);
}

#[gpui::test]
fn leaving_the_evidence_closes_the_preview(cx: &mut TestAppContext) {
    // Given a file on show
    let (_harness, mut model) = evidence();
    let fake = Fake::default();
    let mut quick_look = QuickLook::new(fake.clone());
    model.quick_look = Some(file("a.png"));
    cx.update(|cx| quick_look.follow(Some(&mut model), cx))
        .unwrap();

    // When the evidence goes away
    cx.update(|cx| quick_look.follow(None, cx)).unwrap();

    // Then the preview closes
    assert_eq!(fake.0.borrow().calls, [Some(file("a.png")), None]);
}

#[gpui::test]
fn a_file_handed_to_another_app_can_be_opened_again(cx: &mut TestAppContext) {
    // Given a preview that hands files to another app
    let (_harness, mut model) = evidence();
    let fake = Fake::default();
    fake.0.borrow_mut().hands_over = true;
    let mut quick_look = QuickLook::new(fake.clone());

    // When the same file is asked for twice
    for _ in 0..2 {
        model.quick_look = Some(file("a.png"));
        cx.update(|cx| quick_look.follow(Some(&mut model), cx))
            .unwrap();
        assert_eq!(model.quick_look, None);
    }

    // Then it's handed over twice
    assert_eq!(
        fake.0.borrow().calls,
        [Some(file("a.png")), Some(file("a.png"))]
    );
}

#[gpui::test]
fn a_preview_that_fails_clears_the_model_and_says_why(cx: &mut TestAppContext) {
    // Given a preview that can't open
    let (_harness, mut model) = evidence();
    let fake = Fake::default();
    fake.0.borrow_mut().fails = true;
    let mut quick_look = QuickLook::new(fake);
    model.quick_look = Some(file("a.png"));

    // When a file is asked for
    let error = cx
        .update(|cx| quick_look.follow(Some(&mut model), cx))
        .unwrap_err();

    // Then the error comes back and the model forgets
    assert_eq!(error.message, "no window");
    assert_eq!(model.quick_look, None);
}
