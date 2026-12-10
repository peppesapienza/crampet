//! `SelectorGradeBadge.swift`: a selector's robustness, A (best) to F. Mirrors the domain's
//! `ElementSelector.Grade`, which the design system can't import (ADR-0014); Features maps one to
//! the other.

use gpui::prelude::*;
use gpui::{App, FontWeight, Pixels, Window, div, px};

use crate::ActiveTheme;
use crate::components::status::StatusTone;
use crate::tokens::{Radius, TextStyle, TypeStyled, wash};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelectorGrade {
    A,
    B,
    C,
    D,
    /// By screen coordinates: the worst, so it's the one grade drawn solid.
    F,
}

impl SelectorGrade {
    pub const ALL: [Self; 5] = [Self::A, Self::B, Self::C, Self::D, Self::F];

    pub fn letter(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::F => "F",
        }
    }

    pub fn tone(self) -> StatusTone {
        match self {
            Self::A => StatusTone::Pass,
            Self::B => StatusTone::Agent,
            Self::C => StatusTone::Attention,
            Self::D | Self::F => StatusTone::Fail,
        }
    }

    /// The one grade drawn solid.
    pub fn is_solid(self) -> bool {
        self == Self::F
    }
}

const SIDE: Pixels = px(20.);

/// A selector's grade as a letter in a tinted square: `SelectorGradeBadge::new(SelectorGrade::B)`.
#[derive(Debug, IntoElement)]
pub struct SelectorGradeBadge {
    grade: SelectorGrade,
}

impl SelectorGradeBadge {
    pub fn new(grade: SelectorGrade) -> Self {
        Self { grade }
    }
}

impl RenderOnce for SelectorGradeBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let color = self.grade.tone().color(&theme);
        let solid = self.grade.is_solid();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(SIDE)
            .rounded(Radius::BADGE)
            .code_style(TextStyle::Caption)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if solid { theme.canvas() } else { color })
            .bg(if solid { color } else { wash(color) })
            .child(self.grade.letter())
    }
}
