//! The gallery (R-O6): every component of the design system in each of its states, in both
//! appearances, in place of previews. A page is a title and a function that draws it,
//! so a later crate (agent-feed, features) adds its own by passing more [`GalleryPage`]s to
//! [`Gallery::new`].

pub mod pages;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, SharedString, Window, div, px};

use crampet_design_system::{
    ActiveTheme, Appearance, Button, ButtonKind, ControlSize, Page, PageHeader, SectionLabel,
    Space, Stroke, TextStyle, Theme, TypeStyled,
};

/// One page of the gallery.
#[derive(Debug, Clone, Copy)]
pub struct GalleryPage {
    pub title: &'static str,
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

impl GalleryPage {
    /// The title as a file name: `"Space and radius"` is `space-and-radius`.
    pub fn slug(&self) -> String {
        self.title
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("-")
    }
}

const SIDEBAR_WIDTH: gpui::Pixels = px(200.);

/// The gallery's window: the pages in a sidebar, the selected one beside it, and a switch between
/// the light and dark appearances (D57).
#[derive(Debug)]
pub struct Gallery {
    title: SharedString,
    pages: Vec<GalleryPage>,
    selected: usize,
}

impl Gallery {
    pub fn new(title: impl Into<SharedString>, pages: Vec<GalleryPage>) -> Self {
        Self {
            title: title.into(),
            pages,
            selected: 0,
        }
    }

    pub fn pages(&self) -> &[GalleryPage] {
        &self.pages
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.pages.len().saturating_sub(1));
        cx.notify();
    }

    pub fn set_appearance(appearance: Appearance, cx: &mut Context<Self>) {
        Theme::set(appearance, cx);
        cx.notify();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let other = match theme.appearance {
            Appearance::Light => Appearance::Dark,
            Appearance::Dark => Appearance::Light,
        };
        let page = self.pages.get(self.selected).copied();
        let sidebar = div()
            .id("pages")
            .flex()
            .flex_col()
            .flex_none()
            .gap(Space::XXS)
            .w(SIDEBAR_WIDTH)
            .h_full()
            .p(Space::MD)
            .overflow_y_scroll()
            .bg(theme.sidebar())
            .border_r(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .child(
                div()
                    .pb(Space::SM)
                    .child(SectionLabel::new(self.title.clone())),
            )
            .children(self.pages.iter().enumerate().map(|(index, page)| {
                let selected = index == self.selected;
                div()
                    .id(("page", index))
                    .px(Space::SM)
                    .py(Space::XS)
                    .rounded(crampet_design_system::Radius::CONTROL)
                    .text_style(TextStyle::Callout)
                    .text_color(if selected {
                        theme.ink()
                    } else {
                        theme.ink_muted()
                    })
                    .when(selected, |row| {
                        row.bg(theme.raised()).font_weight(FontWeight::MEDIUM)
                    })
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(cx.listener(move |gallery, _, _, cx| gallery.select(index, cx)))
                    .child(page.title)
            }))
            .child(div().flex_1())
            .child(
                Button::new(
                    "appearance",
                    format!("{} appearance", capitalised(other.name())),
                )
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .on_click(cx.listener(move |_, _, _, cx| Gallery::set_appearance(other, cx))),
            );
        let content = page.map(|page| {
            Page::new(("gallery-page", self.selected))
                .header(PageHeader::new(
                    page.title,
                    format!("{} appearance", capitalised(theme.appearance.name())),
                ))
                .child((page.render)(window, cx))
        });
        div()
            .flex()
            .size_full()
            .bg(theme.canvas())
            .text_color(theme.ink())
            .text_style(TextStyle::Body)
            .child(sidebar)
            .child(div().flex_1().h_full().children(content))
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_system_page_has_its_own_file_name() {
        // Given every page's file name
        let slugs: Vec<String> = pages::all().iter().map(GalleryPage::slug).collect();

        // When duplicates are removed
        let mut unique = slugs.clone();
        unique.sort();
        unique.dedup();

        // Then there were none
        assert_eq!(unique.len(), slugs.len(), "{slugs:?}");
        assert!(slugs.contains(&"space-and-radius".to_owned()));
    }
}
