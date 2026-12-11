//! The type scale: a dense one, as a tool that's read all day needs (D83). 13 pt text, 12 pt for
//! what supports it, and nothing under 11 pt that has to be read.
//!
//! Text is in the OS's own UI font. Code is in Lilex (OFL, notice in `assets/lilex/LICENSE`,
//! shipped as [`LILEX_LICENSE`]), bundled so an id or a selector has the same shape on every OS:
//! [`load_fonts`] registers it.

use std::borrow::Cow;

use gpui::{App, FontWeight, Pixels, Styled, px};

/// A text style. A component that wants a heavier weight sets it on top
/// (`.font_weight(FontWeight::MEDIUM)`).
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
            Self::LargeTitle => 22.,
            Self::Title2 => 15.,
            Self::Headline | Self::Body => 13.,
            Self::Callout => 12.,
            Self::Subheadline | Self::Caption => 11.,
            Self::Caption2 => 10.,
        })
    }

    pub fn weight(self) -> FontWeight {
        match self {
            Self::Headline => FontWeight::SEMIBOLD,
            _ => FontWeight::NORMAL,
        }
    }

    /// Even numbers, so a line centres on a whole pixel in a row of even height.
    pub fn line_height(self) -> Pixels {
        px(match self {
            Self::LargeTitle => 28.,
            Self::Title2 => 20.,
            Self::Headline | Self::Body => 18.,
            Self::Callout => 16.,
            Self::Subheadline | Self::Caption | Self::Caption2 => 14.,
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

const MONO_FAMILY: &str = "Lilex";

/// Lilex's licence, for the app's About window and the packages.
pub const LILEX_LICENSE: &str = include_str!("../../assets/lilex/LICENSE");

/// Registers the bundled fonts; without it code falls back to the OS's default font. Every app
/// calls it before it opens a window.
pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 2] = [
        include_bytes!("../../assets/lilex/Lilex-Regular.ttf"),
        include_bytes!("../../assets/lilex/Lilex-Bold.ttf"),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
    {
        eprintln!("warning: couldn't load the code font: {error:#}");
    }
}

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
