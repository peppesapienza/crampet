//! The lines of an agent's steps under its message (shadcn's Trace).

use std::ops::Range;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, FontWeight, Hsla, Radians, SharedString,
    Styled, Window, div, ease_out_quint, px,
};

use crampet_design_system::{
    ActiveTheme, ColorToken, Icon, QUARTER_TURN, Radius, SelectableText, Space, Stroke, TextStyle,
    Theme, TypeStyled,
};

use crate::shimmer::Shimmer;

/// Where a step an agent takes stands. The title says it too, in words, since colour and motion
/// alone don't reach everyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TraceStatus {
    Done,
    /// In progress: the title is in the present tense and shimmers.
    Running,
    Failed,
    /// Done, with something to look at.
    Warning,
    /// Not started, as a plan's later step.
    Pending,
}

impl TraceStatus {
    pub const ALL: [Self; 5] = [
        Self::Done,
        Self::Running,
        Self::Failed,
        Self::Warning,
        Self::Pending,
    ];

    /// The icon's colour; `tint` colours it when the status doesn't (a marked step's check).
    pub fn icon_color(self, tint: Option<Hsla>, theme: &Theme) -> Hsla {
        match self {
            Self::Done => tint.unwrap_or_else(|| theme.ink_subtle()),
            Self::Running => theme.running(),
            Self::Failed => theme.fail(),
            Self::Warning => theme.attention(),
            Self::Pending => theme.ink_subtle(),
        }
    }

    pub fn title_color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Done | Self::Warning => theme.ink_muted(),
            Self::Running => theme.ink(),
            Self::Failed => theme.fail(),
            Self::Pending => theme.ink_subtle(),
        }
    }

    pub fn detail_color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Failed => theme.fail().opacity(0.8),
            _ => theme.ink_subtle(),
        }
    }
}

/// The lines of an agent's steps, on a hairline that ties them to the message above.
#[derive(Default, IntoElement)]
pub struct Trace {
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Trace").finish_non_exhaustive()
    }
}

impl Trace {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for Trace {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Trace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(Space::XXS)
            .w_full()
            .pl(Space::MD)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(Stroke::HAIRLINE)
                    .bg(cx.theme().hairline()),
            )
            .children(self.children)
    }
}

const LINE_MIN_HEIGHT: gpui::Pixels = px(22.);

/// One step: an icon, a one-line title that truncates and a detail (a target, a count, a
/// duration) that doesn't.
#[derive(Debug, IntoElement)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent modifiers, each set by its own builder method"
)]
pub struct TraceLine {
    id: ElementId,
    icon: Icon,
    title: SharedString,
    target: Option<SharedString>,
    medium: bool,
    detail: Option<SharedString>,
    code_detail: bool,
    status: TraceStatus,
    tint: Option<ColorToken>,
    reduce_motion: bool,
    selectable: bool,
}

impl TraceLine {
    /// `id` keeps a running line's shimmer across frames.
    pub fn new(id: impl Into<ElementId>, icon: Icon, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            title: title.into(),
            target: None,
            medium: false,
            detail: None,
            code_detail: false,
            status: TraceStatus::Done,
            tint: None,
            reduce_motion: false,
            selectable: false,
        }
    }

    /// Its title and detail can be selected and copied. Not for a disclosure's label, which a
    /// click opens.
    #[must_use]
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }

    /// What the step acted on, after the title in code type: `Tapped #home.continue`.
    #[must_use]
    pub fn target(mut self, target: impl Into<SharedString>) -> Self {
        self.target = Some(target.into());
        self
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self.code_detail = false;
        self
    }

    /// A detail that's an id, in code type: the flow a draft writes.
    #[must_use]
    pub fn code_detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self.code_detail = true;
        self
    }

    #[must_use]
    pub fn status(mut self, status: TraceStatus) -> Self {
        self.status = status;
        self
    }

    /// Colours the icon when the status doesn't: a marked step's check.
    #[must_use]
    pub fn tint(mut self, tint: ColorToken) -> Self {
        self.tint = Some(tint);
        self
    }

    /// The title in the medium weight, as a summary line's.
    #[must_use]
    pub fn medium(mut self) -> Self {
        self.medium = true;
        self
    }

    #[must_use]
    pub fn reduce_motion(mut self, reduce: bool) -> Self {
        self.reduce_motion = reduce;
        self
    }
}

impl RenderOnce for TraceLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let tint = self.tint.map(|tint| theme.color(tint));
        let (words, code) = titled(self.title, self.target);
        let detail_id = ElementId::NamedChild(self.id.clone().into(), "detail".into());
        let title = div()
            .min_w_0()
            .when(self.medium, |title| title.font_weight(FontWeight::MEDIUM))
            .child(
                Shimmer::new(self.id, words, self.status.title_color(&theme))
                    .code(code)
                    .active(self.status == TraceStatus::Running)
                    .reduce_motion(self.reduce_motion)
                    .selectable(self.selectable),
            );
        div()
            .flex()
            .items_center()
            .min_h(LINE_MIN_HEIGHT)
            .min_w_0()
            .text_style(TextStyle::Callout)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(Space::LG)
                            .child(
                                self.icon
                                    .image()
                                    .size(Icon::size_for(TextStyle::Callout))
                                    .color(self.status.icon_color(tint, &theme)),
                            ),
                    )
                    .child(title)
                    .children(self.detail.map(|detail| {
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .map(|line| {
                                if self.code_detail {
                                    line.code()
                                } else {
                                    line.text_style(TextStyle::Caption)
                                }
                            })
                            .text_color(self.status.detail_color(&theme))
                            .map(|line| {
                                if self.selectable {
                                    line.child(SelectableText::new(detail_id, detail))
                                } else {
                                    line.child(detail)
                                }
                            })
                    })),
            )
    }
}

/// A line's words, `title target`, and which of them are the target.
fn titled(
    title: SharedString,
    target: Option<SharedString>,
) -> (SharedString, Option<Range<usize>>) {
    match target {
        Some(target) => {
            let start = title.len() + 1;
            let words = format!("{title} {target}");
            let end = words.len();
            (words.into(), Some(start..end))
        }
        None => (title, None),
    }
}

/// How long opening or closing takes.
const DISCLOSE: Duration = Duration::from_millis(200);

/// Whether a disclosure shows its content: the person's choice once they made one, else open
/// while it runs.
pub fn is_expanded(choice: Option<bool>, is_running: bool) -> bool {
    choice.unwrap_or(is_running)
}

/// The person's choice, kept across frames by the disclosure's id.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisclosureChoice(pub Option<bool>);

/// A line that opens to more: a summary to its steps, a step to its output. Closed by default and
/// open while it runs, until the person opens or closes it.
#[derive(IntoElement)]
pub struct TraceDisclosure {
    id: ElementId,
    is_running: bool,
    label: AnyElement,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for TraceDisclosure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceDisclosure")
            .field("id", &self.id)
            .field("is_running", &self.is_running)
            .finish_non_exhaustive()
    }
}

impl TraceDisclosure {
    /// `id` keeps the person's choice across frames; it must be unique in the window.
    pub fn new(id: impl Into<ElementId>, label: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            is_running: false,
            label: label.into_any_element(),
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn running(mut self, is_running: bool) -> Self {
        self.is_running = is_running;
        self
    }
}

impl ParentElement for TraceDisclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TraceDisclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let choice =
            window.use_keyed_state(self.id.clone(), cx, |_, _| DisclosureChoice::default());
        let chose = choice.read(cx).0.is_some();
        let expanded = is_expanded(choice.read(cx).0, self.is_running);
        let toggle = choice;
        // Distinct for each disclosure: its siblings would otherwise share one fade.
        let fade = ElementId::from((self.id.clone(), "content"));
        div()
            .flex()
            .flex_col()
            .gap(Space::XXS)
            .w_full()
            .child(
                div()
                    .id(self.id)
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .px(Space::XS)
                    .mx(-Space::XS)
                    .rounded(Radius::CONTROL)
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(move |_, _, cx| {
                        toggle.update(cx, |choice, cx| {
                            choice.0 = Some(!expanded);
                            cx.notify();
                        });
                    })
                    .child(div().flex_1().min_w_0().child(self.label))
                    .child({
                        // `chevron.right` at caption2, turned down when open.
                        let chevron = Icon::ChevronRight
                            .image()
                            .size(Icon::size_for(TextStyle::Caption2))
                            .color(theme.ink_subtle());
                        let (from, to) = if expanded {
                            (Radians(0.), QUARTER_TURN)
                        } else {
                            (QUARTER_TURN, Radians(0.))
                        };
                        if chose {
                            // Turned as the person opens or closes it.
                            chevron.rotate_animated(
                                ("chevron", usize::from(expanded)),
                                from,
                                to,
                                DISCLOSE,
                            )
                        } else {
                            chevron.rotate(to)
                        }
                    }),
            )
            .when(expanded, |disclosure| {
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .pl(Space::XL)
                    .children(self.children);
                // It fades in only on a person's click: what's open because it runs is just there.
                if chose {
                    disclosure.child(content.with_animation(
                        fade,
                        Animation::new(DISCLOSE).with_easing(ease_out_quint()),
                        Styled::opacity,
                    ))
                } else {
                    disclosure.child(content)
                }
            })
    }
}

/// A step's output under its line: a message, a log, a file.
#[derive(Default, IntoElement)]
pub struct TraceDetail {
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for TraceDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceDetail").finish_non_exhaustive()
    }
}

impl TraceDetail {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for TraceDetail {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TraceDetail {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div().w_full().pb(Space::XS).child(
            div()
                .w_full()
                .px(Space::MD)
                .py(Space::SM)
                .rounded(Radius::CONTROL)
                .bg(theme.raised())
                .code()
                .text_color(theme.ink_muted())
                .children(self.children),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_follows_the_title_and_is_the_part_in_code() {
        // When a title has a target
        let (words, code) = titled("Tapped".into(), Some("#home.continue".into()));

        // Then the target follows, marked as code
        assert_eq!(words, "Tapped #home.continue");

        // When / Then without one there's no code
        assert_eq!(&words[code.expect("a target")], "#home.continue");
        assert_eq!(
            titled("Read the screen".into(), None),
            ("Read the screen".into(), None)
        );
    }

    #[test]
    fn a_disclosure_opens_while_running_until_the_person_chooses() {
        // When / Then the person's choice wins over running
        assert!(!is_expanded(None, false));
        assert!(is_expanded(None, true));
        assert!(!is_expanded(Some(false), true));
        assert!(is_expanded(Some(true), false));
    }
}
