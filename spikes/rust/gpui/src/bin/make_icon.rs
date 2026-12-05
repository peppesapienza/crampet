//! Spike #269: draws the placeholder icon the packages use (Crampet has no icon yet:
//! `apps/macos`'s AppIcon set is empty). `cargo run --bin make_icon -- packaging/icons/icon.png`.

fn main() {
    let out = std::env::args().nth(1).expect("an output path");
    let size = 1024u32;
    let image = image::RgbaImage::from_fn(size, size, |x, y| {
        // A rounded square, indigo to violet, with a white ring: enough to tell it apart in a Dock.
        let (fx, fy) = (x as f32 / size as f32 - 0.5, y as f32 / size as f32 - 0.5);
        let corner = (fx.abs() - 0.32).max(0.0).hypot((fy.abs() - 0.32).max(0.0));
        if corner > 0.1 {
            return image::Rgba([0, 0, 0, 0]);
        }
        let r = fx.hypot(fy);
        if (0.2..0.27).contains(&r) {
            return image::Rgba([255, 255, 255, 255]);
        }
        let t = y as f32 / size as f32;
        image::Rgba([(79.0 + 60.0 * t) as u8, (70.0 - 20.0 * t) as u8, 229, 255])
    });
    image.save(out).unwrap();
}
