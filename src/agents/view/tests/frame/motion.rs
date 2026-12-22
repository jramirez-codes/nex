//! Rows gliding and fading, and the rows and layout kept between frames.

use super::*;

#[test]
fn rows_glide_when_the_list_changes_and_snap_with_animations_off() {
    for animate in [true, false] {
        let ctx = context(animate);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        let list = Agents::new(vec![agent(1, None), agent(2, None)]);
        settle(&ctx, &mut pane, &list, &mut time);
        let was = drawn_y(&pane, time, 2);
        // 2 needs you now: it moves up into its own section, over 1.
        let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::NeedsYou)]);
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
        let to = pane.view.motion.rows.get(&key(2)).unwrap().target_y();
        assert!(to < was);
        if animate {
            frame(&ctx, &mut pane, &list, &mut time, vec![]);
            let mid = drawn_y(&pane, time, 2);
            assert!(mid < was && mid > to, "gliding: {to} < {mid} < {was}");
            assert!(pane.view.motion.busy(time));
            settle(&ctx, &mut pane, &list, &mut time);
        }
        assert_eq!(drawn_y(&pane, time, 2), to);
        assert!(!pane.view.motion.busy(time));
    }
}

#[test]
fn a_gone_row_fades_out_where_it_was_and_a_new_one_fades_in() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let at = drawn_y(&pane, time, 2);
    let list = Agents::new(vec![agent(1, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let it = pane.view.motion.rows.get(&key(2)).expect("still drawn");
    assert!(it.leaving && it.opacity(time) < 1.0 && it.opacity(time) > 0.0, "{}", it.opacity(time));
    assert_eq!(it.y(time), at, "where it was");
    assert_eq!(stops(&pane), [1], "and no stop");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none(), "gone once faded");

    let list = Agents::new(vec![agent(1, None), agent(3, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let fresh = pane.view.motion.rows.get(&key(3)).unwrap();
    assert!(fresh.opacity(time) < 1.0, "fading in");
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.rows.get(&key(3)).unwrap().opacity(time), 1.0);
}

#[test]
fn the_last_row_going_leaves_the_empty_state_once_it_has_faded() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &Agents::new(vec![agent(1, None)]), &mut time);
    let none = Agents::new(vec![]);
    frame(&ctx, &mut pane, &none, &mut time, vec![]);
    assert!(!pane.view.motion.rows.is_empty(), "fading");
    settle(&ctx, &mut pane, &none, &mut time);
    assert!(pane.view.motion.rows.is_empty());
}

#[test]
fn the_rows_arent_made_again_while_the_generation_is_the_same() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let rows = Arc::clone(pane.view.rows.as_ref().unwrap());
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
    // A new list, even of the same agents, is new rows.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame(&ctx, &mut pane, &again, &mut time, vec![]);
    assert!(!Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
}

#[test]
fn the_layout_is_kept_until_the_rows_the_width_or_an_open_team_change() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let first = laid(&pane);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&first, &laid(&pane)), "nothing changed: the same layout");

    // A team opens: laid out again, with its rows.
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let open = laid(&pane);
    assert!(!Arc::ptr_eq(&first, &open));
    assert!(Arc::ptr_eq(&open.rows, &first.rows), "the rows themselves are kept");
    assert_eq!(stops(&pane), [1, 2, 3]);

    // A narrower pane: laid out again.
    frame_wide(&ctx, &mut pane, &list, &mut time, 400.0);
    let narrow = laid(&pane);
    assert!(!Arc::ptr_eq(&open, &narrow) && narrow.width == 400.0);
    assert!(narrow.layout.metrics.narrow);

    // A new list (even of the same agents): new rows, laid out again.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame_wide(&ctx, &mut pane, &again, &mut time, 400.0);
    let relisted = laid(&pane);
    assert!(!Arc::ptr_eq(&relisted.rows, &narrow.rows));
}
