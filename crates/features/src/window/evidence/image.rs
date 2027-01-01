//! A screenshot file drawn in the shape of the glass.

use std::path::Path;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Div, Image, ImageFormat, ObjectFit, Pixels, div, img};

use crampet_design_system::{Stroke, Theme};

/// A screenshot from the session's folder, in the shape of the glass; a raised stand-in while it
/// doesn't read.
pub(crate) fn evidence_image(file: &Path, width: impl FnOnce(f32) -> Pixels, theme: Theme) -> Div {
    let bytes = std::fs::read(file).ok();
    let size = bytes.as_deref().and_then(image_size);
    let ratio = size.map_or(
        crampet_design_system::components::device_frame::DEFAULT_ASPECT_RATIO,
        |(w, h)| w / h,
    );
    let width = width(ratio);
    let radius = width * crampet_design_system::components::device_frame::CORNER_RADIUS_SHARE;
    let frame = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width / ratio)
        .rounded(radius)
        .overflow_hidden()
        .bg(theme.raised());
    let Some(bytes) = bytes.filter(|_| size.is_some()) else {
        return frame;
    };
    let format = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    frame
        .child(
            img(Arc::new(Image::from_bytes(format, bytes)))
                .size_full()
                // `overflow_hidden` clips to the rectangle only: the picture rounds itself.
                .rounded(radius)
                .object_fit(ObjectFit::Fill),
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

/// A PNG's or a JPEG's size in pixels, from its header.
#[expect(
    clippy::cast_precision_loss,
    reason = "an image's pixels, far inside f32"
)]
pub fn image_size(bytes: &[u8]) -> Option<(f32, f32)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) && bytes.len() >= 24 {
        let read = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        return Some((read(16) as f32, read(20) as f32));
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xFF {
            return None;
        }
        let marker = bytes[at + 1];
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        // The start-of-frame markers, save the ones that aren't (DHT, JPG, DAC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let height = u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]);
            let width = u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]);
            return Some((f32::from(width), f32::from(height)));
        }
        at += 2 + length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_png_and_a_jpeg_size() {
        // Given a PNG header and a recorded JPEG
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1179u32.to_be_bytes());
        png.extend_from_slice(&2556u32.to_be_bytes());

        // When / Then each gives its size, other bytes none
        assert_eq!(image_size(&png), Some((1179., 2556.)));
        let jpeg = std::fs::read(
            crampet_workspace::sessions::SessionReplay::fixture_folder("fixture-flows")
                .join("frames/001.jpg"),
        )
        .unwrap();
        let (width, height) = image_size(&jpeg).unwrap();
        assert!(width > 0. && height > width, "{width}x{height}");
        assert_eq!(image_size(b"not an image"), None);
    }
}
