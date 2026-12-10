//! `Font+Crampet.swift`: text uses the system's text styles as they are on macOS (D58), with the
//! sizes, weights and line heights `SwiftUI` resolves them to there (tests/golden/tokens.json). Code
//! is the same styles in the monospaced face.
//!
//! The faces follow R-O12's working assumption: the system UI font and the system monospaced font
//! on each OS, SF Pro and SF Mono on macOS. Dynamic Type has no GPUI counterpart (13 §6).

use gpui::{FontWeight, Pixels, Styled, px};

/// One of the system's text styles. A component that wants a heavier weight sets it on top
/// (`.font_weight(FontWeight::MEDIUM)`), as Swift's `.caption.weight(.medium)` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextStyle {
    LargeTitle,
    Title2,
    Headline,
    Body,
    Callout,
    Subheadline,
    Caption,
    Caption2,
}

impl TextStyle {
    pub const ALL: [Self; 8] = [
        Self::LargeTitle,
        Self::Title2,
        Self::Headline,
        Self::Body,
        Self::Callout,
        Self::Subheadline,
        Self::Caption,
        Self::Caption2,
    ];

    /// `SwiftUI`'s name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::LargeTitle => "largeTitle",
            Self::Title2 => "title2",
            Self::Headline => "headline",
            Self::Body => "body",
            Self::Callout => "callout",
            Self::Subheadline => "subheadline",
            Self::Caption => "caption",
            Self::Caption2 => "caption2",
        }
    }

    pub fn size(self) -> Pixels {
        px(match self {
            Self::LargeTitle => 26.,
            Self::Title2 => 17.,
            Self::Headline | Self::Body => 13.,
            Self::Callout => 12.,
            Self::Subheadline => 11.,
            Self::Caption | Self::Caption2 => 10.,
        })
    }

    pub fn weight(self) -> FontWeight {
        match self {
            Self::Headline => FontWeight::BOLD,
            _ => FontWeight::NORMAL,
        }
    }

    /// The font's own line height at this size on macOS (ascent + descent + leading of SF Pro).
    /// GPUI's default would be the golden ratio times the size.
    pub fn line_height(self) -> Pixels {
        px(match self {
            Self::LargeTitle => 32.,
            Self::Title2 => 22.,
            Self::Headline | Self::Body => 16.,
            Self::Callout => 15.,
            Self::Subheadline => 14.,
            Self::Caption | Self::Caption2 => 13.,
        })
    }
}

/// The two faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Typeface {
    /// The system UI font: SF Pro on macOS, Segoe UI on Windows, the desktop's on Linux. GPUI
    /// resolves `.SystemUIFont` on each.
    System,
    /// Ids, selectors, YAML and logs.
    Mono,
}

impl Typeface {
    pub fn family(self) -> &'static str {
        match self {
            Self::System => ".SystemUIFont",
            Self::Mono => MONO_FAMILY,
        }
    }
}

/// The system's monospaced face. SF Mono ships with macOS but isn't installed as a family apps can
/// name, so Menlo, which is, stands in until GPUI can ask for the system's monospaced font
/// (flagged on #302). Windows 11 has Cascadia Mono; Linux has fontconfig's `monospace`.
#[cfg(target_os = "macos")]
const MONO_FAMILY: &str = "Menlo";
#[cfg(target_os = "windows")]
const MONO_FAMILY: &str = "Cascadia Mono";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MONO_FAMILY: &str = "monospace";

/// Text styles on any styled element.
pub trait TypeStyled: Styled + Sized {
    /// `style` in the system face.
    #[must_use]
    fn text_style(self, style: TextStyle) -> Self {
        self.typeface(style, Typeface::System)
    }

    /// `style` in the monospaced face, as Swift's `.monospaced()`.
    #[must_use]
    fn code_style(self, style: TextStyle) -> Self {
        self.typeface(style, Typeface::Mono)
    }

    /// Swift's `Font.code`: ids, selectors, YAML and logs.
    #[must_use]
    fn code(self) -> Self {
        self.code_style(TextStyle::Callout)
    }

    #[must_use]
    fn typeface(self, style: TextStyle, typeface: Typeface) -> Self {
        self.font_family(typeface.family())
            .text_size(style.size())
            .line_height(style.line_height())
            .font_weight(style.weight())
    }
}

impl<T: Styled> TypeStyled for T {}
