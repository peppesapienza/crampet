//! Geometry: the overlap of two rectangles, and how a rectangle is written.

use crampet_primitives::Rect;

#[test]
fn the_intersection_is_the_overlap_or_none() {
    // Given a 400 by 800 screen
    let screen = Rect::new(0.0, 0.0, 400.0, 800.0);

    // When / Then the overlap is returned, or none when there is none
    for (name, rect, expected) in [
        (
            "partly off the left edge",
            Rect::new(-10.0, 700.0, 100.0, 300.0),
            Some(Rect::new(0.0, 700.0, 90.0, 100.0)),
        ),
        ("below the screen", Rect::new(0.0, 800.0, 100.0, 10.0), None),
        ("zero width", Rect::new(10.0, 10.0, 0.0, 50.0), None),
    ] {
        assert_eq!(rect.intersection(&screen), expected, "{name}");
    }
}

#[test]
fn a_rect_reads_rounded_to_a_tenth_of_a_point_as_swift_writes_it() {
    // Given a rect with fractional coordinates
    let rect = Rect::new(152.66666, 498.33333, 96.66666, 20.33333);

    // When / Then it is described rounded to a tenth of a point, with `.0` on whole numbers
    assert_eq!(rect.to_string(), "(152.7, 498.3, 96.7×20.3)");
    assert_eq!(
        Rect::new(0.0, 700.0, 90.0, 100.0).to_string(),
        "(0.0, 700.0, 90.0×100.0)"
    );
}

#[test]
fn a_rect_encodes_as_flat_fields() {
    // When it is encoded
    let json = serde_json::to_string(&Rect::new(1.5, 2.0, 3.0, 4.0)).unwrap();

    // Then its fields are flat
    assert_eq!(json, r#"{"x":1.5,"y":2.0,"width":3.0,"height":4.0}"#);
}
