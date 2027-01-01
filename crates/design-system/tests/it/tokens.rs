//! What the palette promises (D83): every ink reads on every pane it's drawn on. The values
//! themselves are in `tokens/`, the one place to change them.

use crampet_design_system::tokens::{Appearance, ColorToken, WASH_OPACITY};
use gpui::Rgba;

/// WCAG 2.2's contrast ratio for text.
const AA: f32 = 4.5;

const PANES: [ColorToken; 3] = [ColorToken::Canvas, ColorToken::Sidebar, ColorToken::Surface];

fn luminance(color: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `ink` at `opacity` over `pane`.
fn over(ink: Rgba, pane: Rgba, opacity: f32) -> Rgba {
    let mix = |ink: f32, pane: f32| ink * opacity + pane * (1. - opacity);
    Rgba {
        r: mix(ink.r, pane.r),
        g: mix(ink.g, pane.g),
        b: mix(ink.b, pane.b),
        a: 1.,
    }
}

/// Each pair under AA, to fix them all at once.
fn failures(pairs: impl IntoIterator<Item = (String, Rgba, Rgba)>) -> Vec<String> {
    pairs
        .into_iter()
        .filter_map(|(name, ink, pane)| {
            let ratio = contrast(ink, pane);
            (ratio < AA).then(|| format!("{name}: {ratio:.2}"))
        })
        .collect()
}

fn on_every_pane(inks: &[ColorToken], panes: &[ColorToken]) -> Vec<String> {
    failures(Appearance::ALL.into_iter().flat_map(|appearance| {
        inks.iter().flat_map(move |ink| {
            panes.iter().map(move |pane| {
                (
                    format!("{} on {} ({})", ink.name(), pane.name(), appearance.name()),
                    ink.rgba(appearance),
                    pane.rgba(appearance),
                )
            })
        })
    }))
}

#[test]
fn every_ink_reads_where_it_is_drawn() {
    use ColorToken::{
        Attention, Fail, Glacier, Ink, InkMuted, InkSubtle, Pass, PrimaryAction, PrimaryActionInk,
        Raised, Running,
    };
    let statuses = [Pass, Fail, Attention, Running];
    // Given each ink with the panes it's drawn on
    for (name, inks, panes) in [
        ("text", &[Ink, InkMuted, InkSubtle, Glacier][..], &PANES[..]),
        ("a selected row", &[Ink, InkMuted], &[Raised]),
        ("a status", &statuses, &PANES),
        ("the primary button", &[PrimaryActionInk], &[PrimaryAction]),
    ] {
        // When / Then every pair reaches AA in both appearances
        assert_eq!(on_every_pane(inks, panes), [""; 0], "{name}");
    }

    // When / Then a status reads on its own wash too
    let washed = Appearance::ALL.into_iter().flat_map(|appearance| {
        statuses.into_iter().map(move |status| {
            let ink = status.rgba(appearance);
            let pane = over(ink, ColorToken::Canvas.rgba(appearance), WASH_OPACITY);
            (
                format!("{} on its wash ({})", status.name(), appearance.name()),
                ink,
                pane,
            )
        })
    });
    assert_eq!(failures(washed), [""; 0]);
}
