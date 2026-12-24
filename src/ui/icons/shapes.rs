//! Icons drawn as vector shapes, scaled to their rect: folders, files and notes, chevrons, list and
//! grid, check marks, the keyboard. Those the icon font has are in
//! [codicons](crate::ui::icons::codicons).

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

/// An eye (an agent being viewed): an almond outline around its pupil, a filled one when
/// `on`, a ring when not.
pub fn icon_eye(p: &Painter, r: Rect, c: Color32, on: bool) {
    let ctr = r.center();
    let w = r.width() / 2.0;
    let h = r.height() * 0.36;
    const N: usize = 10;
    // Two arcs meeting at the corners: the upper lid left to right, the lower one back.
    let lid = |t: f32, sign: f32| {
        let x = -w + 2.0 * w * t;
        ctr + Vec2::new(x, sign * h * (1.0 - (x / w).powi(2)))
    };
    let mut pts: Vec<Pos2> = (0..=N).map(|i| lid(i as f32 / N as f32, -1.0)).collect();
    pts.extend((1..N).map(|i| lid(1.0 - i as f32 / N as f32, 1.0)));
    p.add(Shape::closed_line(pts, Stroke::new(1.3_f32, c)));
    let pupil = h * 0.62;
    if on {
        p.circle_filled(ctr, pupil, c);
    } else {
        p.circle_stroke(ctr, pupil - 0.4, Stroke::new(1.2_f32, c));
    }
}

/// Three dots, one above the other (more options), as tall as the Agents pane's chevron in a 9-point `r`.
pub fn icon_more_vertical(p: &Painter, r: Rect, c: Color32) {
    let radius = r.height() * 0.125;
    let step = r.height() / 2.0 - radius;
    for k in [-1.0, 0.0, 1.0] {
        p.circle_filled(r.center() + Vec2::new(0.0, step * k), radius, c);
    }
}

/// A filled folder: a tab on the upper left and a body below it.
pub fn icon_folder(p: &Painter, r: Rect, c: Color32) {
    let tab_h = (r.height() * 0.22).max(2.0);
    let tab = Rect::from_min_size(r.min, Vec2::new(r.width() * 0.45, tab_h + 2.0));
    p.rect_filled(tab, 1.5, c);
    let body = Rect::from_min_max(Pos2::new(r.left(), r.top() + tab_h), r.max);
    p.rect_filled(body, 2, c);
    // A faint highlight on the front flap gives it some depth.
    let flap = Rect::from_min_max(Pos2::new(body.left(), body.top() + body.height() * 0.3), body.max);
    p.rect_filled(flap, 2, Color32::from_white_alpha(28));
}

/// "New folder": a folder's outline, its tab upper left, with a plus in its middle.
pub fn icon_folder_new(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.4_f32, c);
    let r = r.shrink(0.7);
    // Where the body starts under the tab, and where the tab's slope leaves it.
    let shoulder = r.top() + r.height() * 0.2;
    let tab = r.left() + r.width() * 0.38;
    const RADIUS: f32 = 2.0;
    let corners = [
        (Pos2::new(r.right() - RADIUS, shoulder + RADIUS), -std::f32::consts::FRAC_PI_2),
        (Pos2::new(r.right() - RADIUS, r.bottom() - RADIUS), 0.0),
        (Pos2::new(r.left() + RADIUS, r.bottom() - RADIUS), std::f32::consts::FRAC_PI_2),
        (Pos2::new(r.left() + RADIUS, r.top() + RADIUS), std::f32::consts::PI),
    ];
    let mut path: Vec<Pos2> = vec![Pos2::new(tab, r.top()), Pos2::new(tab + r.width() * 0.14, shoulder)];
    for (centre, start) in corners {
        for i in 0..=4 {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / 4.0;
            path.push(centre + RADIUS * Vec2::new(a.cos(), a.sin()));
        }
    }
    p.add(Shape::closed_line(path, s));
    let m = Pos2::new(r.center().x, (shoulder + r.bottom()) / 2.0);
    let arm = r.height() * 0.22;
    p.line_segment([m - Vec2::new(arm, 0.0), m + Vec2::new(arm, 0.0)], s);
    p.line_segment([m - Vec2::new(0.0, arm), m + Vec2::new(0.0, arm)], s);
}

/// An outlined page with a folded top-right corner.
pub fn icon_file(p: &Painter, r: Rect, c: Color32) {
    let w = r.height() * 0.78;
    let r = Rect::from_center_size(r.center(), Vec2::new(w, r.height()));
    let fold = w * 0.35;
    let s = Stroke::new(1.2_f32, c);
    let pts = vec![r.left_top(), Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right(), r.top() + fold), r.right_bottom(), r.left_bottom()];
    p.add(Shape::closed_line(pts, s));
    p.add(Shape::line(
        vec![Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right() - fold, r.top() + fold), Pos2::new(r.right(), r.top() + fold)],
        s,
    ));
}

/// A note's page: an outline with a folded corner and two short lines of text.
pub fn icon_note_page(p: &Painter, r: Rect, c: Color32) {
    let h = r.height().min(r.width() * 1.25);
    let w = h * 0.8;
    let r = Rect::from_center_size(r.center(), Vec2::new(w, h));
    let fold = w * 0.38;
    let s = Stroke::new(1.2_f32, c);
    let pts = vec![r.left_top(), Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right(), r.top() + fold), r.right_bottom(), r.left_bottom()];
    p.add(Shape::closed_line(pts, s));
    p.add(Shape::line(
        vec![Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right() - fold, r.top() + fold), Pos2::new(r.right(), r.top() + fold)],
        s,
    ));
    for k in 0..2 {
        let y = r.top() + h * (0.58 + 0.2 * k as f32);
        let end = if k == 0 { r.right() - w * 0.22 } else { r.right() - w * 0.4 };
        p.add(Shape::line_segment([Pos2::new(r.left() + w * 0.22, y), Pos2::new(end, y)], s));
    }
}

/// The Notes group's glyph: two offset pages, the back one's edge showing up and to the
/// right of the front one.
pub fn icon_note_stack(p: &Painter, r: Rect, c: Color32) {
    let h = r.height().min(r.width() * 1.25) * 0.86;
    let w = h * 0.8;
    let off = h * 0.14;
    let total = Vec2::new(w + off, h + off);
    let origin = r.center() - total / 2.0;
    let s = Stroke::new(1.2_f32, c);
    let front = Rect::from_min_size(Pos2::new(origin.x, origin.y + off), Vec2::new(w, h));
    // The back page's top and right edges, from the front page's top-left corner's row.
    let back_left = origin.x + off;
    let back_top = origin.y;
    p.add(Shape::line(
        vec![
            Pos2::new(back_left, front.top()),
            Pos2::new(back_left, back_top),
            Pos2::new(back_left + w, back_top),
            Pos2::new(back_left + w, back_top + h),
        ],
        s,
    ));
    p.add(Shape::line_segment([Pos2::new(front.right(), back_top + h), Pos2::new(back_left + w, back_top + h)], s));
    p.add(Shape::rect_stroke(front, 1.5, s, StrokeKind::Inside));
    for k in 0..2 {
        let y = front.top() + h * (0.4 + 0.22 * k as f32);
        p.add(Shape::line_segment([Pos2::new(front.left() + w * 0.22, y), Pos2::new(front.right() - w * (0.22 + 0.18 * k as f32), y)], s));
    }
}

/// "New note": a dashed rounded square with a small `+` in it.
pub fn icon_note_new(p: &Painter, r: Rect, c: Color32) {
    let side = r.width().min(r.height());
    let sq = Rect::from_center_size(r.center(), Vec2::splat(side)).shrink(0.6);
    let s = Stroke::new(1.2_f32, c);
    let radius = 6.0_f32.min(side / 3.0);
    let k = radius * 0.5;
    // The outline as a path: four sides and four quarter arcs, dashed.
    let mut path: Vec<Pos2> = Vec::new();
    let corners = [
        (Pos2::new(sq.right() - radius, sq.top() + radius), -std::f32::consts::FRAC_PI_2),
        (Pos2::new(sq.right() - radius, sq.bottom() - radius), 0.0),
        (Pos2::new(sq.left() + radius, sq.bottom() - radius), std::f32::consts::FRAC_PI_2),
        (Pos2::new(sq.left() + radius, sq.top() + radius), std::f32::consts::PI),
    ];
    for (centre, start) in corners {
        for i in 0..=6 {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
            path.push(centre + radius * Vec2::new(a.cos(), a.sin()));
        }
    }
    path.push(path[0]);
    p.extend(Shape::dashed_line(&path, s, 3.0, 2.5));
    let m = r.center();
    let arm = (side * 0.2).max(k);
    p.add(Shape::line_segment([m - Vec2::new(arm, 0.0), m + Vec2::new(arm, 0.0)], s));
    p.add(Shape::line_segment([m - Vec2::new(0.0, arm), m + Vec2::new(0.0, arm)], s));
}

/// An upward chevron (parent folder).
pub fn icon_chevron_up(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(0.0, k * 0.3);
    p.add(Shape::line(vec![ctr + Vec2::new(-k, 0.0), ctr + Vec2::new(0.0, -k), ctr + Vec2::new(k, 0.0)], s));
}

/// A left-pointing chevron (Back).
pub fn icon_chevron_left(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(-k * 0.3, 0.0);
    p.add(Shape::line(vec![ctr + Vec2::new(k * 0.75, -k), ctr + Vec2::new(-k * 0.25, 0.0), ctr + Vec2::new(k * 0.75, k)], s));
}

/// A right-pointing chevron (Forward).
pub fn icon_chevron_right(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(k * 0.3, 0.0);
    p.add(Shape::line(vec![ctr + Vec2::new(-k * 0.75, -k), ctr + Vec2::new(k * 0.25, 0.0), ctr + Vec2::new(-k * 0.75, k)], s));
}

/// Three horizontal lines with leading dots (list view).
pub fn icon_list(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.3_f32, c);
    for k in 0..3 {
        let y = r.top() + r.height() * (0.2 + 0.3 * k as f32);
        p.circle_filled(Pos2::new(r.left() + 1.5, y), 1.2, c);
        p.line_segment([Pos2::new(r.left() + 5.0, y), Pos2::new(r.right(), y)], s);
    }
}

/// A 2×2 block of rounded squares (grid view).
pub fn icon_grid(p: &Painter, r: Rect, c: Color32) {
    let gap = r.width() * 0.16;
    let cell = (r.width() - gap) / 2.0;
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let min = r.min + Vec2::new(x * (cell + gap), y * (cell + gap));
        p.rect_stroke(Rect::from_min_size(min, Vec2::splat(cell)), 1.5, Stroke::new(1.2_f32, c), StrokeKind::Inside);
    }
}

/// A check mark alone (copied).
pub fn icon_tick(p: &Painter, r: Rect, c: Color32) {
    let s = r.width().min(r.height());
    let ctr = r.center();
    let at = |x: f32, y: f32| ctr + Vec2::new(x, y) * s;
    p.add(Shape::line(vec![at(-0.3, 0.0), at(-0.08, 0.24), at(0.32, -0.22)], Stroke::new(1.6_f32, c)));
}

/// A round selection check: an outline when off, a filled disc with a tick when on.
pub fn icon_check(p: &Painter, r: Rect, c: Color32, on: bool) {
    let ctr = r.center();
    let rad = r.width().min(r.height()) / 2.0;
    if on {
        p.circle_filled(ctr, rad, c);
        let k = rad * 0.5;
        let s = Stroke::new(1.6_f32, Color32::WHITE);
        p.add(Shape::line(vec![ctr + Vec2::new(-k, 0.0), ctr + Vec2::new(-k * 0.25, k * 0.7), ctr + Vec2::new(k, -k * 0.6)], s));
    } else {
        p.circle_filled(ctr, rad, Color32::from_black_alpha(60));
        p.circle_stroke(ctr, rad - 0.6, Stroke::new(1.2_f32, c));
    }
}

/// A keyboard: a rounded outline with two rows of keys and a space bar.
pub fn icon_keyboard(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let body = Rect::from_center_size(r.center(), Vec2::new(w, w * 0.64));
    p.rect_stroke(body, (w * 0.14) as u8, Stroke::new(1.5_f32, c), StrokeKind::Middle);

    // Keys: two rows of five, then a space bar, laid out inside the outline's padding.
    let pad = w * 0.16;
    let inner = body.shrink2(Vec2::new(pad, pad * 0.85));
    let key = w * 0.085;
    let row_gap = (inner.height() - key * 3.0) / 2.0;
    for row in 0..2 {
        let y = inner.top() + key / 2.0 + row as f32 * (key + row_gap);
        let step = (inner.width() - key) / 4.0;
        for col in 0..5 {
            let x = inner.left() + key / 2.0 + col as f32 * step;
            p.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::splat(key)), 1, c);
        }
    }
    let space_w = inner.width() * 0.56;
    let space = Rect::from_center_size(Pos2::new(inner.center().x, inner.bottom() - key / 2.0), Vec2::new(space_w, key));
    p.rect_filled(space, 1, c);
}

/// A keyboard with a small down chevron under it: put the keyboard away (as iOS's dismiss key).
pub fn icon_keyboard_hide(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let kb = Rect::from_center_size(r.center() - Vec2::new(0.0, w * 0.12), Vec2::splat(w * 0.92));
    icon_keyboard(p, kb, c);
    let k = w * 0.11;
    let tip = Pos2::new(r.center().x, r.center().y + w * 0.44);
    p.add(Shape::line(vec![tip + Vec2::new(-k * 1.3, -k), tip, tip + Vec2::new(k * 1.3, -k)], Stroke::new(1.5_f32, c)));
}

/// The Control key's mark (⌃): a wide, shallow caret.
pub fn icon_control(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let ctr = r.center() + Vec2::new(0.0, w * 0.06);
    let (dx, dy) = (w * 0.34, w * 0.26);
    let s = Stroke::new(1.8_f32, c);
    p.add(Shape::line(vec![ctr + Vec2::new(-dx, dy / 2.0), ctr + Vec2::new(0.0, -dy / 2.0), ctr + Vec2::new(dx, dy / 2.0)], s));
}
