//! Where the Changes pane's glass is, and what stays plain.

use crate::git_diff::view::tests::Harness;

#[test]
fn the_pane_draws() {
    for width in [900.0, 420.0] {
        assert!(!Harness::new(width).shapes.is_empty());
    }
}
