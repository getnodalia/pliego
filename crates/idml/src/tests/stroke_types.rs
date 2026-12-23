//! Every stroke type InDesign ships comes back as itself.

#[test]
fn built_in_stroke_types_round_trip() {
    for name in [
        "Triple_Stroke",
        "ThickThinThick",
        "ThinThickThin",
        "ThickThick",
        "ThickThin",
        "ThinThick",
        "ThinThin",
        "Japanese Dots",
        "White Diamond",
        "Left Slant Hash",
        "Right Slant Hash",
        "Straight Hash",
        "Wavy",
        "Canned Dotted",
        "Canned Dashed 3x2",
        "Canned Dashed 4x4",
        "Dashed",
        "Solid",
    ] {
        let id = format!("StrokeStyle/$ID/{name}");
        assert_eq!(crate::names::stroke_type_out(&crate::names::stroke_type_in(&id)), id);
    }
}
