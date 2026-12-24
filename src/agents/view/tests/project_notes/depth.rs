//! Folders' depth shows at every level, past where members' indent stops.

use nex_host::notes::MAX_DEPTH;

use super::folders::lib_of;
use super::*;

#[test]
fn every_level_sits_further_in_than_the_one_holding_it_with_its_connector_under_it() {
    let files: Vec<String> = (0..=MAX_DEPTH).flat_map(|d| ["a", "b"].map(|n| format!("{}{n}{d}.md", "f/".repeat(d)))).collect();
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let rows = rows_with(vec![at(1, DIR)], &lib_of(&names));
    for width in [400.0, 800.0] {
        let l = layout(&rows, width, &open_all(&rows));
        let placed = |i: usize| l.rows.iter().find(|p| p.row == i).expect("shown");
        let mut lefts = std::collections::HashMap::new();
        let mut deepest = 0;
        for (i, row) in rows.rows.iter().enumerate().filter(|(_, r)| r.note.is_some() && r.level > 0) {
            let (p, parent) = (placed(i), placed(row.parent.expect("a parent")));
            let at = format!("{} at level {} and {width}", row.name, row.level);
            assert!(p.avatar.left() > parent.avatar.left(), "{at}");
            assert_eq!(*lefts.entry(row.level).or_insert(p.avatar.left()), p.avatar.left(), "{at}: siblings line up");
            let arm = l.slots.iter().find(|(r, _)| r.width() > 0.0 && (r.center().y - p.avatar.center().y).abs() < 0.01);
            let arm = arm.expect("an arm").0;
            assert!((arm.left() - parent.avatar.center().x).abs() < 0.01, "{at}: in its parent's column");
            assert!(arm.width() >= 2.5 && arm.right() < p.avatar.left(), "{at}: {arm:?}");
            deepest = deepest.max(row.level);
        }
        assert_eq!(deepest, MAX_DEPTH + 1);
    }
}
