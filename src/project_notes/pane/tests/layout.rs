//! Where the page's column goes.

use super::*;

#[test]
fn the_column_is_centred_and_never_wider_than_the_page() {
    let wide = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)));
    assert_eq!(wide, (160.0, 840.0));
    let narrow = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 600.0)));
    assert_eq!(narrow, (28.0, 272.0));
}
