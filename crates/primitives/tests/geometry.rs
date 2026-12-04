//! Ported from `Tests/PrimitivesTests/GeometryTests.swift`.

use crampet_primitives::Rect;

#[test]
fn intersection_is_the_overlap() {
    let screen = Rect::new(0.0, 0.0, 400.0, 800.0);
    assert_eq!(
        Rect::new(-10.0, 700.0, 100.0, 300.0).intersection(&screen),
        Some(Rect::new(0.0, 700.0, 90.0, 100.0))
    );
    assert_eq!(
        Rect::new(0.0, 800.0, 100.0, 10.0).intersection(&screen),
        None
    );
    assert_eq!(Rect::new(10.0, 10.0, 0.0, 50.0).intersection(&screen), None);
}

#[test]
fn rect_description_rounds_to_a_tenth_of_a_point() {
    let rect = Rect::new(152.66666, 498.33333, 96.66666, 20.33333);
    assert_eq!(rect.to_string(), "(152.7, 498.3, 96.7×20.3)");
    // Swift spells a whole number with `.0`.
    assert_eq!(
        Rect::new(0.0, 700.0, 90.0, 100.0).to_string(),
        "(0.0, 700.0, 90.0×100.0)"
    );
}

#[test]
fn geometry_encodes_as_flat_fields() {
    let json = serde_json::to_string(&Rect::new(1.5, 2.0, 3.0, 4.0)).unwrap();
    assert_eq!(json, r#"{"x":1.5,"y":2.0,"width":3.0,"height":4.0}"#);
}
