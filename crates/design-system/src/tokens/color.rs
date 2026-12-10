//! `Color+Tokens.swift` and `Colors.xcassets`: each token has a designed light and dark value (D57).
//! tests/tokens.rs checks every one against the Swift build's.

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
    Canvas canvas "canvas" light 0xFB_FB_FC dark 0x0B_0B_0D;
    /// The sidebar, the inspector and side panels: the system's chrome painted flat (D56).
    Sidebar sidebar "sidebar" light 0xF4_F4_F6 dark 0x0F_0F_12;
    Surface surface "surface" light 0xFF_FF_FF dark 0x13_13_17;
    /// Selected rows, inputs, and hovered or pressed controls.
    Raised raised "raised" light 0xF0_F0_F3 dark 0x1A_1A_1F;
    /// Borders do the work shadows would: only floating layers get a shadow.
    Hairline hairline "hairline" light 0xE4_E4_E9 dark 0x24_24_2B;
    HairlineStrong hairline_strong "hairlineStrong" light 0xD3_D3_DA dark 0x33_33_3C;
    Ink ink "ink" light 0x16_16_1A dark 0xED_ED_F1;
    InkMuted ink_muted "inkMuted" light 0x55_55_5F dark 0xA0_A0_AB;
    InkSubtle ink_subtle "inkSubtle" light 0x8A_8A_95 dark 0x6C_6C_78;
    /// The one accent: focus, links and agent activity, never status.
    Glacier glacier "glacier" light 0x0F_8F_84 dark 0x5F_D4_C6;
    /// Accents beside glacier that only tell agents apart (an agent's badge), never status.
    Iris iris "iris" light 0x6E_5F_D6 dark 0xA9_9B_FF;
    Ember ember "ember" light 0xC2_6A_1F dark 0xF0_A3_5E;
    /// The primary button: ink on light, a dark fill lit by the accent on dark, so the one main
    /// action stands out without a white block in the dark chrome.
    PrimaryAction primary_action "primaryAction" light 0x16_16_1A dark 0x10_2E_2B;
    PrimaryActionInk primary_action_ink "primaryActionInk" light 0xFB_FB_FC dark 0x5F_D4_C6;
    Pass pass "pass" light 0x1F_9D_55 dark 0x4C_C8_7F;
    /// Failed, and destructive actions.
    Fail fail "fail" light 0xD9_3F_3F dark 0xF2_6D_6D;
    Running running "running" light 0x2F_6F_E0 dark 0x6E_A8_FF;
    /// Needs input: an agent's question, a proposal waiting for review.
    Attention attention "attention" light 0xB7_79_1F dark 0xF2_B8_4B;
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
