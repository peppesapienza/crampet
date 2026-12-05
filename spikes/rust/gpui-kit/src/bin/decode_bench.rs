//! Spike #267, no window needed: what a mirror frame costs before GPUI paints it, per scale and
//! encoding, and whether the decoded pixels reach a `RenderImage` without a copy.
//! `cargo run --release --bin decode_bench`.

use std::io::Cursor;
use std::time::Instant;

use gpui_kit::RenderImage;
use gpui_kit_spike::percentile;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{Frame, ImageFormat};
use smallvec::SmallVec;

const ROUNDS: usize = 200;

fn main() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../packages/ui/Fixtures/sessions/fixture-flows/frames"
    );
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let sources: Vec<_> = paths
        .iter()
        .map(|p| image::load_from_memory(&std::fs::read(p).unwrap()).unwrap())
        .collect();

    println!(
        "| Frame | Format | KB | Decode p50 / p99 (ms) | RGB→RGBA p50 (ms) | Swizzle p50 (ms) | `from_elem` → RenderImage p50 (µs), same buffer | `smallvec![]` → RenderImage p50 (µs), same buffer |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    for (w, h) in [(398, 865), (603, 1311), (1206, 2622)] {
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            let encoded: Vec<Vec<u8>> = sources
                .iter()
                .map(|s| {
                    let rgb = s
                        .resize_exact(w, h, image::imageops::FilterType::Triangle)
                        .to_rgb8();
                    let mut out = Vec::new();
                    match format {
                        ImageFormat::Png => {
                            rgb.write_with_encoder(PngEncoder::new(Cursor::new(&mut out)))
                                .unwrap();
                        }
                        _ => rgb
                            .write_with_encoder(JpegEncoder::new_with_quality(
                                Cursor::new(&mut out),
                                60,
                            ))
                            .unwrap(),
                    }
                    out
                })
                .collect();
            let (mut decode, mut expand, mut swizzle) = (vec![], vec![], vec![]);
            let (mut cloned, mut moved) = (vec![], vec![]);
            let (mut cloned_same, mut moved_same) = (true, true);
            for i in 0..ROUNDS {
                let bytes = &encoded[i % encoded.len()];
                let t = Instant::now();
                let decoded = image::load_from_memory_with_format(bytes, format).unwrap();
                decode.push(ms(t));
                // JPEG and these PNGs decode to RGB: GPUI wants 4 bytes a pixel, so this is a copy.
                let t = Instant::now();
                let mut rgba = decoded.into_rgba8();
                expand.push(ms(t));
                let t = Instant::now();
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                swizzle.push(ms(t));
                // GPUI's own decode path (`decode_static_image`) builds the SmallVec with
                // `from_elem`, which clones its element: a copy of every pixel.
                let other = rgba.clone();
                let before = rgba.as_ptr();
                let t = Instant::now();
                let image = RenderImage::new(SmallVec::from_elem(Frame::new(rgba), 1));
                cloned.push(ms(t) * 1000.0);
                cloned_same &= image.as_bytes(0).unwrap().as_ptr() == before;
                let before = other.as_ptr();
                let t = Instant::now();
                let image = RenderImage::new(smallvec::smallvec![Frame::new(other)]);
                moved.push(ms(t) * 1000.0);
                moved_same &= image.as_bytes(0).unwrap().as_ptr() == before;
            }
            let kb =
                encoded.iter().map(Vec::len).sum::<usize>() as f64 / encoded.len() as f64 / 1024.0;
            println!(
                "| {w}×{h} | {format:?} | {kb:.0} | {:.2} / {:.2} | {:.2} | {:.2} | {:.1}, {cloned_same} | {:.1}, {moved_same} |",
                percentile(&decode, 50.0),
                percentile(&decode, 99.0),
                percentile(&expand, 50.0),
                percentile(&swizzle, 50.0),
                percentile(&cloned, 50.0),
                percentile(&moved, 50.0),
            );
        }
    }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}
