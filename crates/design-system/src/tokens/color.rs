//! The colours: each token has a designed light and dark value (D57). Panes are told apart by tone
//! first and by a hairline second, so the canvas is the deepest (or whitest) and what sits on it
//! steps away from it (D83). tests/tokens.rs holds every ink to WCAG AA on the panes it's read on.

use gpui::{Hsla, Rgba, rgb};

/// Which of a token's two values to use: the window's appearance, light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

impl From<gpui::WindowAppearance> for Appearance {
    fn from(appearance: gpui::WindowAppearance) -> Self {
        match appearance {
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight => Self::Light,
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// The tint behind text of a token's colour (badges, a failed step's row), so status reads without
/// a second, hand-picked colour per token: Swift's `Color.wash`.
pub const WASH_OPACITY: f32 = 0.12;

macro_rules! tokens {
    ($($(#[$doc:meta])* $variant:ident $method:ident $swift:literal light $light:literal dark $dark:literal;)*) => {
        /// A colour token, named as Swift names it (`hairlineStrong`) by [`ColorToken::name`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ColorToken {
            $($(#[$doc])* $variant,)*
        }

        impl ColorToken {
            /// Every token, in the asset catalog's order of meaning (backgrounds, ink, accents, status, syntax).
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The asset catalog's name for it.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $swift,)*
                }
            }

            /// `0xRRGGBB` in sRGB, opaque.
            pub fn hex(self, appearance: Appearance) -> u32 {
                match (self, appearance) {
                    $(
                        (Self::$variant, Appearance::Light) => $light,
                        (Self::$variant, Appearance::Dark) => $dark,
                    )*
                }
            }
        }

        /// The tokens resolved for one appearance, as call sites use them:
        /// `cx.theme().surface()`.
        impl crate::Theme {
            $(
                $(#[$doc])*
                pub fn $method(&self) -> Hsla {
                    self.color(ColorToken::$variant)
                }
            )*
        }
    };
}

tokens! {
    Canvas canvas "canvas" light 0xFF_FF_FF dark 0x16_18_1D;
    /// The sidebar, the inspector and side panels: the system's chrome painted flat (D56).
    Sidebar sidebar "sidebar" light 0xF5_F6_F8 dark 0x1B_1E_24;
    Surface surface "surface" light 0xFA_FB_FC dark 0x1E_21_28;
    /// Selected rows, inputs, and hovered or pressed controls.
    Raised raised "raised" light 0xE8_EB_F0 dark 0x2A_2E_37;
    /// Borders do the work shadows would: only floating layers get a shadow.
    Hairline hairline "hairline" light 0xE0_E3_E9 dark 0x2A_2E_37;
    HairlineStrong hairline_strong "hairlineStrong" light 0xC9_CE_D7 dark 0x3D_42_4F;
    Ink ink "ink" light 0x1D_21_28 dark 0xDC_DF_E6;
    InkMuted ink_muted "inkMuted" light 0x53_5A_68 dark 0xA6_AC_B9;
    InkSubtle ink_subtle "inkSubtle" light 0x69_70_7F dark 0x83_8A_9A;
    /// The one accent: focus, links and agent activity, never status.
    Glacier glacier "glacier" light 0x0B_77_6D dark 0x63_C9_BD;
    /// Accents beside glacier that only tell agents apart (an agent's badge), never status.
    Iris iris "iris" light 0x64_55_C9 dark 0xA9_9E_F2;
    Ember ember "ember" light 0xA8_57_14 dark 0xE6_A3_63;
    /// The primary button: the accent as a tint under its own ink, so the one main action stands out
    /// in either appearance without a solid block in the chrome.
    PrimaryAction primary_action "primaryAction" light 0xD5_EE_EA dark 0x21_43_42;
    PrimaryActionInk primary_action_ink "primaryActionInk" light 0x0A_5A_52 dark 0x8F_E3_D8;
    Pass pass "pass" light 0x1A_7A_45 dark 0x62_BE_88;
    /// Failed, and destructive actions.
    Fail fail "fail" light 0xC4_31_31 dark 0xEC_74_74;
    Running running "running" light 0x28_60_C8 dark 0x7A_AB_F5;
    /// Needs input: an agent's question, a proposal waiting for review.
    Attention attention "attention" light 0x8A_58_0B dark 0xE2_B2_4C;
    /// YAML in the editor and code views: keys, quoted strings, and plain values (numbers,
    /// booleans, null).
    SyntaxKey syntax_key "syntaxKey" light 0x2F_5F_B3 dark 0x8F_B8_FF;
    SyntaxString syntax_string "syntaxString" light 0x2E_7D_32_u32 dark 0xB8_E0_A0;
    SyntaxValue syntax_value "syntaxValue" light 0x8E_3F_B0 dark 0xE8_B6_FF;
}

impl ColorToken {
    pub fn rgba(self, appearance: Appearance) -> Rgba {
        rgb(self.hex(appearance))
    }
}

/// `color` at [`WASH_OPACITY`].
pub fn wash(color: Hsla) -> Hsla {
    color.opacity(WASH_OPACITY)
}

/// `#RRGGBB`, as the gallery prints a swatch to check it against the design.
pub fn hex_string(value: u32) -> String {
    format!("#{value:06X}")
}
