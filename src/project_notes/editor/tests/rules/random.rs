//! Random notes, and random places in them to click.

use egui::{Pos2, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;

/// What the scrollbar takes of the pane's right side: a click there is not the text's.
pub(super) const SCROLLBAR: f32 = 14.0;

/// Random numbers (xorshift), the same for the same seed.
pub(in crate::project_notes::editor::tests) struct Rng(pub(in crate::project_notes::editor::tests) u64);

impl Rng {
    pub(in crate::project_notes::editor::tests) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    pub(in crate::project_notes::editor::tests) fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// `@` becomes a number, so most lines are told apart by their text.
const LINES: [&str; 32] = [
    "| a@ | b |",
    "|---|---|",
    "|---|---|",
    "| c@ | **d** |",
    "# H@",
    "# H@",
    "## H@",
    "## H@",
    "### H@ **b**",
    "# Same",
    "- i@",
    "- i@",
    "  - c@",
    "  - c@ `x`",
    "    - d@",
    "      - e@",
    "        - [ ] f@",
    "          - g@",
    "            1. h@",
    "- [ ] t@",
    "  - [x] t@",
    "1. n@",
    "  under@",
    "p@ https://a.example/@ end",
    "p@ **bold** -> [l](http://u.v/w) end",
    "same",
    "> q@",
    "",
    "",
    "---",
    "```",
    "long@ words that wrap over a narrow pane and then some",
];

pub(super) fn line(r: &mut Rng, n: &mut usize) -> String {
    *n += 1;
    r.pick(&LINES).replace('@', &n.to_string())
}

/// The note as something else saved it.
pub(super) fn reloaded(r: &mut Rng, e: &Editor, n: &mut usize) -> String {
    let mut lines = e.lines.clone();
    for _ in 0..1 + r.below(2) {
        let at = r.below(lines.len());
        match r.below(3) {
            0 => lines.insert(at, line(r, n)),
            1 if lines.len() > 1 => drop(lines.remove(at)),
            _ => lines[at] = line(r, n),
        }
    }
    lines.join("\n")
}

/// Where a click goes: often on an arrow, dots, a box or a text's start; at times where the last was.
pub(super) fn aim(r: &mut Rng, rig: &Rig, e: &Editor, last: Option<Pos2>) -> Pos2 {
    if let Some(at) = last.filter(|p| p.x < rig.width - SCROLLBAR && r.below(3) == 0) {
        return at;
    }
    let lay = e.layout().expect("laid out");
    let end = lay.lines.iter().filter(|v| !v.hidden).map(|v| v.top + v.height).fold(0.0, f32::max) - e.scroll.pos;
    if end < 560.0 && r.below(6) == 0 {
        return Pos2::new(rig.width / 2.0, end + 30.0);
    }
    let mut spots = Vec::new();
    for (i, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden) {
        spots.extend(lay.fold_arrow(i).map(|a| a.center()));
        spots.extend(lay.fold_dots(i).map(|a| a.center()));
        spots.extend(v.checkbox().map(|a| a.center()));
        spots.push(Pos2::new(v.x + 1.0, v.top + v.pitch / 2.0));
        let cells = v.table.iter().flat_map(|t| &t.cells);
        spots.extend(cells.map(|c| Pos2::new(v.x, v.top) + c.at + Vec2::new(1.0, c.galley.size().y / 2.0)));
        // (Few lines have one: they count for more.)
        let links = v.spans.iter().filter(|s| s.link.is_some()).flat_map(|s| [s; 6]);
        spots.extend(links.map(|s| lay.caret_rect(i, v.marker + s.src.start).center() + Vec2::new(2.0, 0.0)));
    }
    let on_screen: Vec<Pos2> = spots
        .iter()
        .map(|p| *p + Vec2::new(lay.left, -e.scroll.pos))
        .filter(|p| p.y > 1.0 && p.y < 599.0 && p.x > 0.0 && p.x < rig.width - SCROLLBAR)
        .collect();
    if on_screen.is_empty() || r.below(4) == 0 {
        return Pos2::new(1.0 + r.below(rig.width as usize - 15) as f32, 1.0 + r.below(598) as f32);
    }
    r.pick(&on_screen)
}
