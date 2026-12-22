//! Which planned glass on `Mobile` shares one capture: runs of glass painted one right after
//! another and close together.

use crate::Slot;
use crate::geometry::{self, PxRect};

/// How close (points) two glasses come before `Mobile` captures them together.
pub(super) const MERGE_GAP: f32 = 32.0;

/// For each planned glass (its slot and capture region), the first glass of the run it is
/// in and the run's region. A glass joins the run of the glass planned just before it when it
/// is painted right after that glass in the same layer, so nothing is drawn between them, and
/// its region comes within `gap` of the run's: then the run's one capture, taken at its first
/// glass, holds everything each of them reads. Every other glass starts a run of its own.
pub(super) fn share_runs(planned: &[(Option<Slot>, Option<PxRect>)], gap: i32) -> Vec<(usize, Option<PxRect>)> {
    let mut runs: Vec<(usize, Option<PxRect>)> = Vec::with_capacity(planned.len());
    for (i, &(slot, region)) in planned.iter().enumerate() {
        let joined = i.checked_sub(1).and_then(|prev| {
            let (prev_slot, _) = planned[prev];
            let (start, run) = runs[prev];
            let (Some(a), Some(b), Some(run), Some(region)) = (prev_slot, slot, run, region) else { return None };
            if a.layer != b.layer || b.idx != a.idx + 1 {
                return None;
            }
            match geometry::merge_close(&[run, region], gap)[..] {
                [merged] => Some((start, merged)),
                _ => None,
            }
        });
        match joined {
            Some((start, merged)) => {
                for run in &mut runs[start..] {
                    run.1 = Some(merged);
                }
                runs.push((start, Some(merged)));
            }
            None => runs.push((i, region)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(x: i32, y: i32, w: i32, h: i32) -> PxRect {
        PxRect { x, y, w, h }
    }

    fn slot(layer: &str, idx: usize) -> Option<Slot> {
        Some(Slot { layer: egui::LayerId::new(egui::Order::Middle, egui::Id::new(layer)), idx })
    }

    #[test]
    fn glass_painted_back_to_back_shares_one_capture() {
        let (a, b, c) = (px(0, 0, 100, 40), px(0, 50, 100, 40), px(0, 100, 100, 40));
        let runs = share_runs(&[(slot("l", 3), Some(a)), (slot("l", 4), Some(b)), (slot("l", 5), Some(c))], 16);
        let all = px(0, 0, 100, 140);
        assert_eq!(runs, vec![(0, Some(all)); 3]);
    }

    #[test]
    fn anything_painted_between_glass_splits_the_run() {
        let (a, b) = (px(0, 0, 100, 40), px(0, 50, 100, 40));
        // Something (a label) at index 4 of the layer.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("l", 5), Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
        // Another layer.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("m", 4), Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
        // Glass from `shape`, whose place isn't known.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (None, Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
    }

    #[test]
    fn far_apart_or_off_screen_glass_captures_alone() {
        let (a, far) = (px(0, 0, 100, 40), px(500, 0, 100, 40));
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("l", 4), Some(far))], 16), vec![(0, Some(a)), (1, Some(far))]);
        assert_eq!(share_runs(&[(slot("l", 3), None), (slot("l", 4), Some(a))], 16), vec![(0, None), (1, Some(a))]);
    }
}
