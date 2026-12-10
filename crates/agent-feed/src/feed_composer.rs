//! `FeedComposer.swift`: the one place a person replies to an agent session (shadcn's Prompt
//! Input): words, a hint on the leading side and the actions the session takes now on the
//! trailing one. While an agent works the field is closed and its prompt says what it's doing.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, EventEmitter, Focusable, SharedString,
    Subscription, Window, div, px,
};

use crampet_design_system::{
    ActiveTheme, Icon, Radius, Space, TextInput, TextInputChrome, TextInputEvent, TextStyle,
    Tooltip, TypeStyled, focus_outline,
};

/// What the composer tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedComposerEvent {
    /// Return with words in the field: what Swift's `.onSubmit` on the composer reads. The field
    /// keeps them; the owner clears it with `set_text` once it sent them.
    Submitted(String),
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

type Slot = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The composer: `cx.new(|cx| FeedComposer::new("Reply to the Worker…", window, cx))`.
pub struct FeedComposer {
    input: Entity<TextInput>,
    prompt: SharedString,
    editable: bool,
    accessory: Option<Slot>,
    actions: Vec<Slot>,
    _input_events: Subscription,
}

impl std::fmt::Debug for FeedComposer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FeedComposer")
            .field("prompt", &self.prompt)
            .field("editable", &self.editable)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<FeedComposerEvent> for FeedComposer {}

/// The lines the field shows, as Swift's `.lineLimit(1...6)`.
pub const LINES: std::ops::RangeInclusive<usize> = 1..=6;

impl FeedComposer {
    /// An editable composer, focused as Swift's `.onAppear` focuses it.
    pub fn new(
        prompt: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = prompt.into();
        let input = cx.new(|cx| {
            TextInput::new(cx)
                .placeholder(prompt.clone())
                .multi_line(LINES)
                .chrome(TextInputChrome::Plain)
        });
        let subscription = cx.subscribe(&input, |this, input, event, cx| {
            if *event == TextInputEvent::Submitted && this.editable {
                let text = input.read(cx).text().to_owned();
                if !text.trim().is_empty() {
                    cx.emit(FeedComposerEvent::Submitted(text));
                }
            }
            cx.notify();
        });
        let handle = input.focus_handle(cx);
        window.focus(&handle, cx);
        Self {
            input,
            prompt,
            editable: true,
            accessory: None,
            actions: Vec::new(),
            _input_events: subscription,
        }
    }

    /// A hint on the leading side, in subtle callout on one line.
    #[must_use]
    pub fn accessory(
        mut self,
        accessory: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.accessory = Some(Box::new(accessory));
        self
    }

    /// An action on the trailing side, such as Send or `StopButton`.
    #[must_use]
    pub fn action(
        mut self,
        action: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.actions.push(Box::new(action));
        self
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    pub fn is_editable(&self) -> bool {
        self.editable
    }

    /// Opens or closes the field; opening focuses it, as Swift's `.onChange(of: isEditable)`.
    pub fn set_editable(&mut self, editable: bool, window: &mut Window, cx: &mut Context<Self>) {
        if editable && !self.editable {
            let handle = self.input.focus_handle(cx);
            window.focus(&handle, cx);
        }
        self.editable = editable;
        self.input
            .update(cx, |input, cx| input.set_enabled(editable, cx));
        cx.notify();
    }
}

impl Render for FeedComposer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focused = self.editable && self.input.focus_handle(cx).contains_focused(window, cx);
        let field = if self.editable {
            div().w_full().child(self.input.clone())
        } else {
            div()
                .w_full()
                .truncate()
                .text_style(TextStyle::Body)
                .text_color(theme.ink_subtle())
                .child(self.prompt.clone())
        };
        let accessory = self.accessory.as_ref().map(|accessory| {
            div()
                .min_w_0()
                .truncate()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child(accessory(window, cx))
        });
        let actions: Vec<AnyElement> = self
            .actions
            .iter()
            .map(|action| action(window, cx))
            .collect();
        let bar = div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .w_full()
            .children(accessory)
            .child(div().flex_1().min_w(Space::SM))
            .child(div().flex().items_center().gap(Space::SM).children(actions));
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .w_full()
            .px(Space::MD)
            .py(Space::SM)
            .bg(theme.surface())
            .child(field)
            .child(bar);
        focus_outline(content, focused, Radius::SHEET, &theme)
    }
}

/// Stops the agent at work, as chat apps' round stop button.
#[derive(IntoElement)]
pub struct StopButton {
    id: ElementId,
    help: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl std::fmt::Debug for StopButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StopButton")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl StopButton {
    const SIZE: f32 = 24.;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            help: None,
            on_click: None,
        }
    }

    #[must_use]
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for StopButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(Self::SIZE))
            .rounded_full()
            .bg(theme.ink())
            .cursor_pointer()
            .when_some(self.help, |button, help| {
                button.tooltip(Tooltip::text(help))
            })
            // `stop.fill` at 9 pt.
            .child(
                Icon::SquareFilled
                    .image()
                    .size(px(9.))
                    .color(theme.canvas()),
            )
            .when_some(self.on_click, |button, handler| button.on_click(handler))
    }
}
