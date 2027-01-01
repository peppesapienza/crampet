//! A picture of a device's screen in the shape of its glass, a recorded JPEG
//! frame drawn at its own aspect ratio inside a hairline.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Image, ImageFormat, ObjectFit, Pixels, Size, Window, div, img};

use crate::ActiveTheme;
use crate::tokens::Stroke;

/// The corner radius of an iPhone's glass as a share of its width.
pub const CORNER_RADIUS_SHARE: f32 = 0.14;
/// What a screen is before any frame says otherwise: an iPhone's.
pub const DEFAULT_ASPECT_RATIO: f32 = 397. / 865.;

/// Width over height of a screen `pixel_size` pixels big, or an iPhone's while it isn't known.
pub fn aspect_ratio(pixel_size: Option<Size<f32>>) -> f32 {
    match pixel_size {
        Some(size) if size.width > 0. && size.height > 0. => size.width / size.height,
        _ => DEFAULT_ASPECT_RATIO,
    }
}

/// The glass's rounding follows the width, and GPUI styles can't read a laid-out width, so the
/// caller gives it.
#[derive(Debug, Clone, IntoElement)]
pub struct DeviceFrame {
    image: Arc<Image>,
    pixel_size: Size<f32>,
    width: Pixels,
}

impl DeviceFrame {
    /// `pixel_size` gives the aspect ratio. GPUI decodes the JPEG once per distinct frame.
    pub fn new(jpeg: impl Into<Vec<u8>>, pixel_size: Size<f32>, width: Pixels) -> Self {
        Self::of(
            Arc::new(Image::from_bytes(ImageFormat::Jpeg, jpeg.into())),
            pixel_size,
            width,
        )
    }

    /// An image made once and kept, so drawing it again neither copies nor hashes its bytes.
    pub fn of(image: Arc<Image>, pixel_size: Size<f32>, width: Pixels) -> Self {
        Self {
            image,
            pixel_size,
            width,
        }
    }
}

impl RenderOnce for DeviceFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let ratio = aspect_ratio(Some(self.pixel_size));
        let radius = self.width * CORNER_RADIUS_SHARE;
        div()
            .relative()
            .flex_none()
            .w(self.width)
            .h(self.width / ratio)
            .rounded(radius)
            .overflow_hidden()
            .bg(theme.raised())
            .child(
                img(self.image)
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(radius),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline_strong()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn falls_back_to_an_iphone_without_a_size() {
        // When / Then no or an empty size is an iPhone's, else its own
        assert_eq!(aspect_ratio(None), DEFAULT_ASPECT_RATIO);
        assert_eq!(aspect_ratio(Some(size(0., 10.))), DEFAULT_ASPECT_RATIO);
        assert_eq!(aspect_ratio(Some(size(200., 400.))), 0.5);
    }
}
