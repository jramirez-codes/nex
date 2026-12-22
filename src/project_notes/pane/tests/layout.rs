//! Where the page's column and a conflict's words go.

use super::*;

#[test]
fn a_narrow_conflict_row_keeps_both_choices_whole() {
    // Wide: the label, then both choices against the right edge.
    let wide = conflict_slots(0.0, 600.0, 140.0, [70.0, 65.0]);
    assert_eq!(wide.choices, [(455.0, 525.0), (535.0, 600.0)]);
    assert_eq!(wide.label, Some(305.0));
    // Too narrow for the label: it goes, and both choices are still whole and inside.
    let narrow = conflict_slots(44.0, 260.0, 140.0, [70.0, 65.0]);
    assert_eq!(narrow.label, None);
    assert_eq!(narrow.choices, [(115.0, 185.0), (195.0, 260.0)]);
    assert!(narrow.choices.iter().all(|&(l, r)| l >= 44.0 && r <= 260.0 && r - l > 60.0));
}

#[test]
fn the_column_is_centred_and_never_wider_than_the_page() {
    let wide = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)));
    assert_eq!(wide, (160.0, 840.0));
    let narrow = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 600.0)));
    assert_eq!(narrow, (28.0, 272.0));
}
