//! `StatusTone.swift`, `StatusDot.swift` and `StatusBadge.swift`: a status at a glance, in the
//! design system's own words. Workspace and Features map session, run and step states to a tone
//! (the design system never imports the domain, ADR-0014).

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, ElementId, FontWeight, Hsla, Pixels, SharedString, Window, div,
    px, transparent_black,
};

use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled, motion, wash};
use crate::{ActiveTheme, Icon, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusTone {
    /// Queued, cancelled, skipped, or a plain tag.
    Neutral,
    Running,
    Pass,
    Fail,
    Attention,
    /// An agent's work: a proposal, a draft.
    Agent,
}

impl StatusTone {
    pub const ALL: [Self; 6] = [
        Self::Neutral,
        Self::Running,
        Self::Pass,
        Self::Fail,
        Self::Attention,
        Self::Agent,
    ];

    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Neutral => theme.ink_subtle(),
            Self::Running => theme.running(),
            Self::Pass => theme.pass(),
            Self::Fail => theme.fail(),
            Self::Attention => theme.attention(),
            Self::Agent => theme.glacier(),
        }
    }

    /// Running and needs-input are the states that change on their own, so only they move.
    pub fn pulses(self) -> bool {
        matches!(self, Self::Running | Self::Attention)
    }
}

const DOT_DIAMETER: Pixels = px(8.);
/// How far the pulse grows, as the prototype's 6 pt ring around an 8 pt dot.
const PULSE_SCALE: f32 = 2.5;
const PULSE_START_OPACITY: f32 = 0.55;

/// A status as a dot, for sidebar sessions and table rows. It's decorative: the row next to it says
/// the status in words.
#[derive(Debug, IntoElement)]
pub struct StatusDot {
    id: ElementId,
    tone: StatusTone,
    reduce_motion: bool,
}

impl StatusDot {
    /// `id` keeps the pulse's animation across frames; it must be unique among siblings.
    pub fn new(id: impl Into<ElementId>, tone: StatusTone) -> Self {
        Self {
            id: id.into(),
            tone,
            reduce_motion: false,
        }
    }

    /// No pulse, as Swift does when the system asks to reduce motion. GPUI doesn't read that
    /// setting yet, so the app passes it.
    #[must_use]
    pub fn reduce_motion(mut self, reduce: bool) -> Self {
        self.reduce_motion = reduce;
        self
    }
}

/// The pulse's diameter and opacity at `progress` (0 to 1) through a beat.
pub fn pulse_at(progress: f32) -> (Pixels, f32) {
    let scale = 1.0 + (PULSE_SCALE - 1.0) * progress;
    (DOT_DIAMETER * scale, PULSE_START_OPACITY * (1.0 - progress))
}

impl RenderOnce for StatusDot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.tone.color(&cx.theme());
        let pulse = self.tone.pulses() && !self.reduce_motion;
        div()
            .relative()
            .flex_none()
            .size(DOT_DIAMETER)
            .when(pulse, |dot| {
                // The pulse grows from the dot's centre, behind it.
                let ring = div().absolute().rounded_full().bg(color).with_animation(
                    self.id,
                    Animation::new(motion::STATUS_DOT_PULSE)
                        .repeat()
                        .with_easing(motion::ease_out),
                    move |ring, progress| {
                        let (diameter, opacity) = pulse_at(progress);
                        let offset = (DOT_DIAMETER - diameter) / 2.;
                        ring.size(diameter)
                            .top(offset)
                            .left(offset)
                            .opacity(opacity)
                    },
                );
                dot.child(ring)
            })
            .child(div().absolute().size(DOT_DIAMETER).rounded_full().bg(color))
    }
}

const BADGE_HEIGHT: Pixels = px(20.);

/// A status in words on its tone's wash: `StatusBadge::new("Executing", StatusTone::Running)`.
/// The caller owns the words.
#[derive(Debug, IntoElement)]
pub struct StatusBadge {
    title: SharedString,
    icon: Option<Icon>,
    tone: StatusTone,
}

impl StatusBadge {
    pub fn new(title: impl Into<SharedString>, tone: StatusTone) -> Self {
        Self {
            title: title.into(),
            icon: None,
            tone,
        }
    }

    /// Shown in place of the dot, e.g. a sparkle for an agent's proposal, at
    /// `.imageScale(.small)`.
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl RenderOnce for StatusBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let neutral = self.tone == StatusTone::Neutral;
        let color = self.tone.color(&theme);
        let marker = match self.icon {
            Some(icon) => icon
                .image()
                .size(Icon::small_size_for(TextStyle::Caption))
                .color(if neutral { theme.ink_muted() } else { color })
                .into_any_element(),
            None => {
                StatusDot::new(ElementId::Name(self.title.clone()), self.tone).into_any_element()
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(Space::XS)
            .h(BADGE_HEIGHT)
            .px(Space::SM)
            .rounded(Radius::BADGE)
            .text_style(TextStyle::Caption)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(if neutral { theme.ink_muted() } else { color })
            .bg(if neutral {
                transparent_black()
            } else {
                wash(color)
            })
            // A neutral badge has no hue to wash with, so it's outlined instead.
            .when(neutral, |badge| {
                badge
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline_strong())
            })
            .child(marker)
            .child(self.title)
    }
}
