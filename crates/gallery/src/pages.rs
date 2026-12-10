//! The design system's pages, in the Swift `Gallery`'s order, then the components it previews on
//! their own (layout, the device mirror, YAML) and the agent feed's gallery.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, FontWeight, HighlightStyle, SharedString, StyledText, Window, div, px,
    size,
};

use crampet_design_system::code::yaml_syntax;
use crampet_design_system::tokens::color::hex_string;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ColorToken, ControlSize, DeviceFrame, DeviceMirror,
    DeviceMirrorStatus, Emphasis, HairlineDivider, Icon, InspectorRow, InspectorSection,
    Interaction, Key, KeyHint, MirrorFrame, Modifiers, PageHeader, Panel, Radius, Rect,
    SectionLabel, SelectorGrade, SelectorGradeBadge, Shortcut, SnapshotWireframe, Space,
    StatusBadge, StatusDot, StatusTone, Stroke, TabPicker, TextField, TextInput, TextStyle,
    TypeStyled, WireframeBox, wash,
};

use crampet_agent_feed::AgentFeedGallery;

use crate::GalleryPage;

/// The design system's pages, then the screens' over the fixtures (debug builds).
pub fn all() -> Vec<GalleryPage> {
    let mut pages = design_system();
    #[cfg(debug_assertions)]
    pages.extend(
        crampet_features::gallery::pages()
            .into_iter()
            .map(|(title, render)| GalleryPage { title, render }),
    );
    pages
}

/// The pages, in order.
pub fn design_system() -> Vec<GalleryPage> {
    vec![
        GalleryPage {
            title: "Color",
            render: color,
        },
        GalleryPage {
            title: "Type",
            render: type_scale,
        },
        GalleryPage {
            title: "Space and radius",
            render: scales,
        },
        GalleryPage {
            title: "Buttons",
            render: buttons,
        },
        GalleryPage {
            title: "Fields and keys",
            render: fields,
        },
        GalleryPage {
            title: "Text input",
            render: text_input,
        },
        GalleryPage {
            title: "Status",
            render: status,
        },
        GalleryPage {
            title: "Layout",
            render: layout,
        },
        GalleryPage {
            title: "Device mirror",
            render: device_mirror,
        },
        GalleryPage {
            title: "Snapshot wireframe",
            render: wireframes,
        },
        GalleryPage {
            title: "YAML",
            render: yaml,
        },
        GalleryPage {
            title: "Agent feed",
            render: agent_feed,
        },
    ]
}

/// A labelled group of samples.
fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::MD)
        .child(SectionLabel::new(title))
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(Space::SM)
}

fn column() -> Div {
    div().flex().flex_col().gap(Space::XL)
}

/// A sample's name, small and mono, as the Swift gallery labels a row.
fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .code_style(TextStyle::Caption)
        .text_color(cx.theme().ink_subtle())
        .child(text.into())
}

const SWATCH_WIDTH: gpui::Pixels = px(132.);
const SWATCH_HEIGHT: gpui::Pixels = px(44.);

/// Every token, the two Swift's gallery leaves out (the primary button's) included.
fn color(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    row()
        .items_start()
        .children(ColorToken::ALL.iter().map(|token| {
            div()
                .flex()
                .flex_col()
                .w(SWATCH_WIDTH)
                .rounded(Radius::GROUP)
                .overflow_hidden()
                .bg(theme.raised())
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline())
                .child(div().h(SWATCH_HEIGHT).bg(theme.color(*token)))
                .child(HairlineDivider)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(Space::XXS)
                        .p(Space::SM)
                        .child(div().code().child(token.name()))
                        .child(caption(hex_string(token.hex(theme.appearance)), cx)),
                )
        }))
        .into_any_element()
}

const TYPE_LABEL_WIDTH: gpui::Pixels = px(96.);

fn type_scale(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let sample = |name: &'static str, text: Div| {
        div()
            .flex()
            .items_baseline()
            .child(caption(name, cx).w(TYPE_LABEL_WIDTH).flex_none())
            .child(text)
    };
    div()
        .flex()
        .flex_col()
        .gap(Space::SM)
        .child(sample(
            "largeTitle",
            div()
                .text_style(TextStyle::LargeTitle)
                .font_weight(FontWeight::SEMIBOLD)
                .child("Flows"),
        ))
        .child(sample(
            "title2",
            div()
                .text_style(TextStyle::Title2)
                .font_weight(FontWeight::SEMIBOLD)
                .child("Delete a single-use card"),
        ))
        .child(sample(
            "headline",
            div().text_style(TextStyle::Headline).child("Steps"),
        ))
        .child(sample(
            "body",
            div()
                .text_style(TextStyle::Body)
                .child("Confirm deleting the card in the alert"),
        ))
        .child(sample(
            "callout",
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_muted())
                .child("Passed 3 of 3 verification runs"),
        ))
        .child(sample(
            "caption",
            div().child(SectionLabel::new("Active sessions")),
        ))
        .child(sample(
            "caption2",
            div()
                .text_style(TextStyle::Caption2)
                .text_color(theme.ink_subtle())
                .child("2 min ago"),
        ))
        .child(sample("code", div().code().child("pay.delete-card · s8")))
        .into_any_element()
}

const RADIUS_SAMPLE: gpui::Size<gpui::Pixels> = size(px(72.), px(44.));

fn scales(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let radius_sample = |name: &'static str, shape: Div| {
        shape
            .relative()
            .flex()
            .items_end()
            .justify_center()
            .pb(Space::XS)
            .w(RADIUS_SAMPLE.width)
            .h(RADIUS_SAMPLE.height)
            .bg(theme.raised())
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline_strong())
            .child(
                div()
                    .code_style(TextStyle::Caption2)
                    .text_color(theme.ink_subtle())
                    .child(name),
            )
    };
    column()
        .child(
            section("Space").child(
                row().items_end().gap(Space::MD).children(
                    crampet_design_system::Space::ALL
                        .iter()
                        .map(|(name, value)| {
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(Space::XS)
                                .child(
                                    div()
                                        .size(*value)
                                        .bg(wash(theme.glacier()))
                                        .border(Stroke::HAIRLINE)
                                        .border_color(theme.glacier()),
                                )
                                .child(caption(*name, cx))
                        }),
                ),
            ),
        )
        .child(
            section("Radius").child(
                row()
                    .gap(Space::MD)
                    .children(
                        Radius::ALL
                            .iter()
                            .map(|(name, value)| radius_sample(name, div().rounded(*value))),
                    )
                    .child(radius_sample("capsule", div().rounded_full())),
            ),
        )
        .child(
            section("Stroke").child(row().gap(Space::MD).children(Stroke::ALL.iter().map(
                |(name, value)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(Space::XS)
                        .child(div().w(px(72.)).h(*value).bg(theme.glacier()))
                        .child(caption(*name, cx))
                },
            ))),
        )
        .into_any_element()
}

/// Each kind at rest, hovered, pressed and disabled, at each size; then the Swift gallery's
/// buttons with an icon and a key hint.
fn buttons(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let title = |kind: ButtonKind| match kind {
        ButtonKind::Primary => "Accept heal",
        ButtonKind::Secondary => "Open YAML",
        ButtonKind::Ghost => "Cancel",
        ButtonKind::Destructive => "Reject",
        ButtonKind::Agent => "Author",
    };
    let states: [(&str, Option<Interaction>, bool); 4] = [
        ("rest", Some(Interaction::Rest), false),
        ("hovered", Some(Interaction::Hovered), false),
        ("pressed", Some(Interaction::Pressed), false),
        ("disabled", None, true),
    ];
    let sizes = [
        ("regular", ControlSize::Regular),
        ("small", ControlSize::Small),
        ("mini", ControlSize::Mini),
        ("large", ControlSize::Large),
    ];
    let mut page = column();
    for (state, forced, disabled) in states {
        page = page.child(
            section_owned(state).child(row().children(ButtonKind::ALL.map(|kind| {
                let button =
                    Button::new(SharedString::from(format!("{state}-{kind:?}")), title(kind))
                        .kind(kind)
                        .disabled(disabled);
                match forced {
                    Some(interaction) => button.forced(interaction),
                    None => button,
                }
            }))),
        );
    }
    for (name, control_size) in sizes {
        page = page.child(
            section_owned(name).child(row().children(ButtonKind::ALL.map(|kind| {
                Button::new(SharedString::from(format!("{name}-{kind:?}")), title(kind))
                    .kind(kind)
                    .size(control_size)
            }))),
        );
    }
    page.child(
        section("With an icon or a key").child(
            row()
                .child(
                    Button::new("run", "Run")
                        .kind(ButtonKind::Primary)
                        .icon(Icon::PlayFilled)
                        .trailing(
                            KeyHint::shortcut(Shortcut::command('r'))
                                .on(theme.primary_action_ink()),
                        ),
                )
                .child(Button::new("new-flow", "New flow").icon(Icon::Sparkles))
                .child(
                    Button::new("author", "Author")
                        .kind(ButtonKind::Agent)
                        .icon(Icon::Sparkles),
                )
                .child(
                    Button::new("inspector", "Inspector")
                        .kind(ButtonKind::Ghost)
                        .icon(Icon::PanelRight)
                        .icon_only(),
                )
                .child(
                    Button::new("live", "Live")
                        .kind(ButtonKind::Secondary)
                        .icon(Icon::CircleDotFilled),
                ),
        ),
    )
    .into_any_element()
}

/// A section titled with a runtime string.
fn section_owned(title: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::MD)
        .child(SectionLabel::new(title.to_owned()))
}

/// The text input (#310), live: Swift's previews show its fields only at rest, which the page
/// before shows.
fn text_input(window: &mut Window, cx: &mut App) -> AnyElement {
    let single = window.use_keyed_state("gallery-single-line", cx, |_, cx| {
        TextInput::new(cx).placeholder("Search flows")
    });
    let multi = window.use_keyed_state("gallery-multi-line", cx, |_, cx| {
        TextInput::new(cx)
            .placeholder("Describe a journey")
            .multi_line(1..=4)
    });
    let filled = window.use_keyed_state("gallery-filled", cx, |_, cx| {
        let mut input = TextInput::new(cx).placeholder("Describe a journey");
        input.set_text("Add a card and pay with it", cx);
        input
    });
    let secret = window.use_keyed_state("gallery-secret", cx, |_, cx| {
        let mut input = TextInput::new(cx).placeholder("API key").secure();
        input.set_text("sk-ant-not-a-real-key", cx);
        input
    });
    let yaml = window.use_keyed_state("gallery-yaml", cx, |_, cx| {
        let mut input = TextInput::new(cx)
            .multi_line(1..=12)
            .code_style(TextStyle::Body)
            .highlighter(yaml_syntax::highlights);
        input.set_text(SAMPLE_YAML.trim_end(), cx);
        input
    });
    let disabled = window.use_keyed_state("gallery-disabled", cx, |_, cx| {
        let mut input = TextInput::new(cx).placeholder("Disabled");
        input.set_enabled(false, cx);
        input
    });
    column()
        .child(
            section("Single line").child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::MD)
                    .w(px(360.))
                    .child(single)
                    .child(filled)
                    .child(secret)
                    .child(disabled),
            ),
        )
        .child(
            section("One to four lines: Shift-Return breaks a line")
                .child(div().w(px(360.)).child(multi)),
        )
        .child(
            section("Highlighted as it's edited: a flow's YAML")
                .child(div().w(px(520.)).child(yaml)),
        )
        .into_any_element()
}

fn fields(_: &mut Window, _: &mut App) -> AnyElement {
    let option_command = Modifiers {
        option: true,
        command: true,
        ..Modifiers::default()
    };
    column()
        .child(
            section("Text fields").child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::MD)
                    .w(px(360.))
                    .child(TextField::new("Search flows"))
                    .child(TextField::new("Describe a journey").value("Add a card and pay with it"))
                    .child(
                        TextField::new("Describe a journey")
                            .value("Add a card and pay with it")
                            .focused(true),
                    )
                    .child(TextField::new("Disabled").disabled(true)),
            ),
        )
        .child(
            section("Tab picker").child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::MD)
                    .child(TabPicker::new("tabs-steps", ["Steps", "YAML", "History"]))
                    .child(TabPicker::new("tabs-yaml", ["Steps", "YAML", "History"]).selected(1)),
            ),
        )
        .child(
            section("Key hints").child(
                row()
                    .child(KeyHint::new("⌘K"))
                    .child(KeyHint::new("⇧⌘R"))
                    .child(KeyHint::shortcut(Shortcut::cancel_action()))
                    .child(KeyHint::shortcut(Shortcut::new(
                        Key::Character('i'),
                        option_command,
                    )))
                    .child(KeyHint::shortcut(Shortcut::new(
                        Key::LeftArrow,
                        Modifiers::default(),
                    )))
                    .child(KeyHint::shortcut(Shortcut::new(
                        Key::Return,
                        Modifiers::default(),
                    ))),
            ),
        )
        .into_any_element()
}

const TONES: [(&str, StatusTone); 6] = [
    ("Queued", StatusTone::Neutral),
    ("Executing", StatusTone::Running),
    ("Passed", StatusTone::Pass),
    ("Failed", StatusTone::Fail),
    ("Needs input", StatusTone::Attention),
    ("Draft", StatusTone::Agent),
];

fn status(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let dots = |reduce_motion: bool| {
        row().gap(Space::LG).children(TONES.map(|(title, tone)| {
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .child(
                    StatusDot::new((title, usize::from(reduce_motion)), tone)
                        .reduce_motion(reduce_motion),
                )
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink_muted())
                        .child(title),
                )
        }))
    };
    column()
        .child(section("Dots").child(dots(false)))
        .child(section("Dots, reduced motion").child(dots(true)))
        .child(
            section("Badges").child(
                row()
                    .children(TONES.map(|(title, tone)| StatusBadge::new(title, tone)))
                    .child(StatusBadge::new("Proposal", StatusTone::Agent).icon(Icon::Sparkles))
                    .child(StatusBadge::new("locked", StatusTone::Neutral).icon(Icon::LockFilled)),
            ),
        )
        .child(
            section("Selector grades")
                .child(row().children(SelectorGrade::ALL.map(SelectorGradeBadge::new))),
        )
        .into_any_element()
}

fn layout(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let table_row = |text: &'static str| {
        div()
            .px(Space::LG)
            .py(Space::SM)
            .text_style(TextStyle::Callout)
            .child(text)
    };
    column()
        .child(section("Panel").child(Panel::new().child("A panel on its own pads its content.")))
        .child(
            section("Panel with a title bar").child(
                Panel::titled("Steps")
                    .trailing("3 steps")
                    .child(table_row("Tap “Add card”"))
                    .child(HairlineDivider)
                    .child(table_row("Type the card's number"))
                    .child(HairlineDivider)
                    .child(table_row("Assert “Card added”")),
            ),
        )
        .child(
            section("Page header").child(
                PageHeader::new("Flows", "12 flows · 3 failing")
                    .action(
                        Button::new("header-new", "New flow")
                            .kind(ButtonKind::Agent)
                            .icon(Icon::Sparkles),
                    )
                    .action(Button::new("header-run", "Run all").kind(ButtonKind::Primary)),
            ),
        )
        .child(
            section("Inspector").child(
                div()
                    .w(px(280.))
                    .p(Space::LG)
                    .bg(theme.sidebar())
                    .rounded(Radius::PANEL)
                    .child(
                        InspectorSection::new("Flow")
                            .child(InspectorRow::new(
                                "Id",
                                div().code().child("pay.delete-card"),
                            ))
                            .child(InspectorRow::new("Steps", "8"))
                            .child(InspectorRow::new(
                                "Grade",
                                SelectorGradeBadge::new(SelectorGrade::B),
                            ))
                            .footer("Recorded on an iPhone 17"),
                    ),
            ),
        )
        .into_any_element()
}

/// DeviceMirror.swift's preview frame: a pale screen with a teal card.
const SAMPLE_FRAME: &[u8] = include_bytes!("../assets/sample-frame.jpg");
const MIRROR_WIDTH: gpui::Pixels = px(130.);

fn device_mirror(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let frame = || MirrorFrame {
        jpeg: SAMPLE_FRAME.to_vec(),
        pixel_size: size(397., 865.),
    };
    let states = [
        (DeviceMirrorStatus::Waiting, false),
        (DeviceMirrorStatus::Live(Some(7.6)), true),
        (DeviceMirrorStatus::Stopped, true),
        (DeviceMirrorStatus::Ended, true),
        (
            DeviceMirrorStatus::Unavailable("This engine didn't start the session.".into()),
            false,
        ),
    ];
    column()
        .child(
            section("Mirror states").child(
                row()
                    .items_start()
                    .gap(Space::LG)
                    .p(Space::LG)
                    .bg(theme.sidebar())
                    .rounded(Radius::PANEL)
                    .children(states.into_iter().map(|(status, has_frame)| {
                        DeviceMirror::new(has_frame.then(frame), status, MIRROR_WIDTH)
                    })),
            ),
        )
        .child(section("Device frame").child(DeviceFrame::new(
            SAMPLE_FRAME,
            size(397., 865.),
            px(200.),
        )))
        .into_any_element()
}

/// A step's screen with its match, and a divergence's with the nearest misses.
fn wireframes(_: &mut Window, _: &mut App) -> AnyElement {
    let boxes = |last: Emphasis| {
        vec![
            WireframeBox::new("title", Rect::new(16., 120., 370., 46.), Some("Pay")),
            WireframeBox::new("card", Rect::new(16., 180., 370., 170.), Some("card")),
            WireframeBox::new("alert", Rect::new(66., 330., 270., 190.), None).surface(),
            WireframeBox::new("cancel", Rect::new(66., 470., 135., 50.), Some("Cancel")),
            WireframeBox::new("delete", Rect::new(201., 470., 135., 50.), Some("Delete"))
                .emphasis(last),
        ]
    };
    let screen = size(402., 874.);
    row()
        .items_start()
        .gap(Space::XL)
        .child(SnapshotWireframe::new(
            screen,
            boxes(Emphasis::Matched),
            px(160.),
        ))
        .child(SnapshotWireframe::new(
            screen,
            boxes(Emphasis::Nearest),
            px(160.),
        ))
        .into_any_element()
}

const SAMPLE_YAML: &str = r#"# Delete a single-use card
id: pay.delete-card
steps:
  - tap: { id: "add-card" }
  - type: { into: number, text: '4242 4242 4242 4242' }
  - wait: 1.5
  - assert: { visible: "Card added", locked: true }
  - back: null
"#;

fn yaml(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> =
        yaml_syntax::highlights(SAMPLE_YAML, &theme);
    Panel::new()
        .child(
            div()
                .code()
                .text_color(theme.ink())
                .child(StyledText::new(SAMPLE_YAML).with_highlights(highlights)),
        )
        .into_any_element()
}

/// `AgentFeedGallery` at its Swift previews' size, 760 by 900.
fn agent_feed(window: &mut Window, cx: &mut App) -> AnyElement {
    let gallery = window.use_keyed_state("gallery-agent-feed", cx, AgentFeedGallery::new);
    let theme = cx.theme();
    div()
        .w(px(760.))
        .h(px(900.))
        .flex_none()
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .overflow_hidden()
        .child(gallery)
        .into_any_element()
}
