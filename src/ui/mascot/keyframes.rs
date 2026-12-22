//! The dog's animation, as the SVG's CSS has it: each part's keyframes over time ([`Track`]), and
//! where every part is at one moment ([`Pose`]).

use egui::Vec2;

/// Length of the wake-up intro, in seconds (the SVG's longest animation).
pub const INTRO: f32 = 3.6;
/// Where the intro's tongue blep begins (80.56% in the SVG). The dog is in its resting pose
/// there, so playing from here to [`INTRO`] is the blep on its own.
pub const BLEP_START: f32 = 2.9;

/// CSS `cubic-bezier(x1, y1, x2, y2)`.
#[derive(Clone, Copy)]
struct Ease(f32, f32, f32, f32);

const EASE_IN_OUT: Ease = Ease(0.42, 0.0, 0.58, 1.0);
const EASE_OUT: Ease = Ease(0.0, 0.0, 0.58, 1.0);

impl Ease {
    fn apply(self, u: f32) -> f32 {
        let Ease(x1, y1, x2, y2) = self;
        let bez = |s: f32, p1: f32, p2: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * p1 + 3.0 * (1.0 - s) * s * s * p2 + s * s * s;
        // x(s) is monotonic for x1, x2 in [0, 1]: bisect for s, then read y.
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if bez(mid, x1, x2) < u { lo = mid } else { hi = mid }
        }
        bez((lo + hi) / 2.0, y1, y2)
    }
}

/// One CSS animation: `duration`, `delay`, timing function and `fill-mode: both`.
struct Track<const N: usize> {
    delay: f32,
    duration: f32,
    ease: Ease,
    /// `(percent, values)`, from 0 to 100.
    keys: &'static [(f32, [f32; N])],
}

impl<const N: usize> Track<N> {
    /// The values at `t` seconds. The timing function eases each keyframe interval.
    fn at(&self, t: f32) -> [f32; N] {
        let pct = ((t - self.delay) / self.duration).clamp(0.0, 1.0) * 100.0;
        let keys = self.keys;
        let i = keys.iter().rposition(|k| k.0 <= pct).unwrap_or(0).min(keys.len() - 2);
        let ((p0, v0), (p1, v1)) = (keys[i], keys[i + 1]);
        let u = if p1 > p0 { ((pct - p0) / (p1 - p0)).clamp(0.0, 1.0) } else { 1.0 };
        let e = self.ease.apply(u);
        std::array::from_fn(|k| v0[k] + (v1[k] - v0[k]) * e)
    }
}

// The SVG's keyframes, plus a head wiggle during the blep (see `TILT`).
const HEAD_SCALE: Track<1> = Track { delay: 0.35, duration: 0.6, ease: Ease(0.3, 1.5, 0.5, 1.0), keys: &[(0.0, [0.12]), (100.0, [1.0])] };

const HEAD_OP: Track<1> = Track { keys: &[(0.0, [0.0]), (30.0, [1.0]), (100.0, [1.0])], ..HEAD_SCALE };
const EAR_L: Track<2> = Track { delay: 0.75, duration: 0.55, ease: Ease(0.3, 1.6, 0.5, 1.0), keys: &[(0.0, [-40.0, 0.4]), (100.0, [0.0, 1.0])] };

const EAR_L_OP: Track<1> =
    Track { delay: 0.75, duration: 0.55, ease: Ease(0.3, 1.6, 0.5, 1.0), keys: &[(0.0, [0.0]), (40.0, [1.0]), (100.0, [1.0])] };
const EAR_R: Track<3> = Track {
    delay: 0.85,
    duration: 0.9,
    ease: EASE_OUT,
    // rotation, scale, opacity
    keys: &[(0.0, [45.0, 0.4, 0.0]), (30.0, [-12.0, 1.0, 1.0]), (55.0, [7.0, 1.0, 1.0]), (78.0, [-3.0, 1.0, 1.0]), (100.0, [0.0, 1.0, 1.0])],
};

const TILT: Track<1> = Track {
    delay: 0.0,
    duration: INTRO,
    ease: EASE_IN_OUT,
    keys: &[
        (0.0, [0.0]),
        (41.67, [0.0]),
        (47.22, [-6.0]),
        (54.17, [-6.0]),
        (56.94, [6.0]),
        (65.28, [6.0]),
        (69.44, [-1.5]),
        (72.22, [0.0]),
        // Not in the SVG: a head wiggle through the blep, so it reads as moving when it
        // plays on its own (switching to Files).
        (81.11, [0.0]),
        (83.33, [-7.0]),
        (86.11, [7.0]),
        (88.89, [-4.0]),
        (91.67, [2.0]),
        (94.44, [0.0]),
        (100.0, [0.0]),
    ],
};

/// translateX, scaleY
const EYES: Track<2> = Track {
    delay: 0.0,
    duration: INTRO,
    ease: EASE_IN_OUT,
    keys: &[
        (0.0, [0.0, 0.1]),
        (26.39, [0.0, 0.1]),
        (30.56, [0.0, 1.15]),
        (33.33, [0.0, 1.0]),
        (41.67, [0.0, 1.0]),
        (47.22, [-2.5, 1.0]),
        (54.17, [-2.5, 1.0]),
        (56.94, [2.5, 1.0]),
        (65.28, [2.5, 1.0]),
        (68.06, [0.0, 1.0]),
        (70.83, [0.0, 1.0]),
        (72.22, [0.0, 0.1]),
        (73.61, [0.0, 1.0]),
        (75.56, [0.0, 0.1]),
        (77.78, [0.0, 1.0]),
        (81.94, [0.0, 1.0]),
        (84.72, [0.0, 0.55]),
        (95.83, [0.0, 0.55]),
        (100.0, [0.0, 1.0]),
    ],
};

/// translate x, y, scale x, y
const NOSE: Track<4> = Track {
    delay: 0.0,
    duration: INTRO,
    ease: EASE_IN_OUT,
    keys: &[
        (0.0, [0.0, 0.0, 1.0, 1.0]),
        (27.78, [0.0, 0.0, 1.0, 1.0]),
        (30.0, [0.0, -0.8, 1.12, 0.9]),
        (32.22, [0.0, 0.0, 1.0, 1.0]),
        (34.44, [0.0, -0.8, 1.12, 0.9]),
        (36.67, [0.0, 0.0, 1.0, 1.0]),
        (38.89, [0.0, -0.8, 1.12, 0.9]),
        (41.67, [0.0, 0.0, 1.0, 1.0]),
        (47.22, [-1.0, 0.0, 1.0, 1.0]),
        (54.17, [-1.0, 0.0, 1.0, 1.0]),
        (56.94, [1.0, 0.0, 1.0, 1.0]),
        (65.28, [1.0, 0.0, 1.0, 1.0]),
        (68.06, [0.0, 0.0, 1.0, 1.0]),
        (81.94, [0.0, 0.0, 1.0, 1.0]),
        (84.72, [0.0, -0.6, 1.06, 1.0]),
        (95.83, [0.0, -0.6, 1.06, 1.0]),
        (100.0, [0.0, 0.0, 1.0, 1.0]),
    ],
};

/// scaleY, opacity
const BLEP: Track<2> = Track {
    delay: 0.0,
    duration: INTRO,
    ease: EASE_IN_OUT,
    keys: &[
        (0.0, [0.01, 0.0]),
        (80.56, [0.01, 0.0]),
        (81.11, [0.05, 1.0]),
        (84.72, [1.1, 1.0]),
        (87.5, [1.0, 1.0]),
        (94.44, [1.0, 1.0]),
        (98.06, [0.05, 1.0]),
        (98.61, [0.01, 0.0]),
        (100.0, [0.01, 0.0]),
    ],
};

/// Every animated value at one moment.
#[derive(Debug, PartialEq)]
pub(super) struct Pose {
    pub(super) tilt: f32,
    pub(super) head_scale: f32,
    pub(super) head_op: f32,
    pub(super) ear_l_rot: f32,
    pub(super) ear_l_scale: f32,
    pub(super) ear_l_op: f32,
    pub(super) ear_r_rot: f32,
    pub(super) ear_r_scale: f32,
    pub(super) ear_r_op: f32,
    pub(super) eyes_x: f32,
    pub(super) eyes_sy: f32,
    pub(super) nose_t: Vec2,
    pub(super) nose_s: Vec2,
    pub(super) tongue_sy: f32,
    pub(super) tongue_op: f32,
}

impl Pose {
    pub(super) fn at(t: f32) -> Self {
        let [tilt] = TILT.at(t);
        let [head_scale] = HEAD_SCALE.at(t);
        let [head_op] = HEAD_OP.at(t);
        let [ear_l_rot, ear_l_scale] = EAR_L.at(t);
        let [ear_l_op] = EAR_L_OP.at(t);
        let [ear_r_rot, ear_r_scale, ear_r_op] = EAR_R.at(t);
        let [eyes_x, eyes_sy] = EYES.at(t);
        let [nx, ny, nsx, nsy] = NOSE.at(t);
        let [tongue_sy, tongue_op] = BLEP.at(t);
        Pose {
            tilt,
            head_scale,
            head_op,
            ear_l_rot,
            ear_l_scale,
            ear_l_op,
            ear_r_rot,
            ear_r_scale,
            ear_r_op,
            eyes_x,
            eyes_sy,
            nose_t: Vec2::new(nx, ny),
            nose_s: Vec2::new(nsx, nsy),
            tongue_sy,
            tongue_op,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::mascot::close;

    #[test]
    fn keyframes_hold_their_ends_and_ease_between() {
        // Before its delay a track holds its first keyframe, after its end the last.
        assert!(close(HEAD_SCALE.at(0.0)[0], 0.12));
        assert!(close(HEAD_SCALE.at(10.0)[0], 1.0));
        // Halfway through a symmetric ease-in-out segment is halfway between its values.
        let mid = (47.22 + 54.17) / 2.0 / 100.0 * INTRO;
        assert!(close(TILT.at(mid)[0], -6.0));
        let mid = (54.17 + 56.94) / 2.0 / 100.0 * INTRO;
        assert!(close(TILT.at(mid)[0], 0.0));
        // The spring overshoots.
        assert!((0..=100).any(|i| HEAD_SCALE.at(0.35 + 0.6 * i as f32 / 100.0)[0] > 1.0));
    }

    #[test]
    fn the_intro_ends_on_the_static_pose() {
        let rest = Pose::at(INTRO);
        assert_eq!(rest, Pose::at(INTRO + 100.0));
        assert!(close(rest.tilt, 0.0) && close(rest.head_scale, 1.0) && close(rest.head_op, 1.0));
        assert!(close(rest.ear_l_rot, 0.0) && close(rest.ear_l_scale, 1.0) && close(rest.ear_l_op, 1.0));
        assert!(close(rest.ear_r_rot, 0.0) && close(rest.ear_r_scale, 1.0) && close(rest.ear_r_op, 1.0));
        assert!(close(rest.eyes_x, 0.0) && close(rest.eyes_sy, 1.0));
        assert_eq!(rest.nose_t, Vec2::ZERO);
        assert_eq!(rest.nose_s, Vec2::splat(1.0));
        assert!(close(rest.tongue_op, 0.0));
    }

    #[test]
    fn the_blep_starts_from_the_resting_pose() {
        let (start, rest) = (Pose::at(BLEP_START), Pose::at(INTRO));
        for (a, b) in [
            (start.tilt, rest.tilt),
            (start.head_scale, rest.head_scale),
            (start.ear_l_rot, rest.ear_l_rot),
            (start.ear_r_rot, rest.ear_r_rot),
            (start.eyes_x, rest.eyes_x),
            (start.eyes_sy, rest.eyes_sy),
            (start.nose_t.y, rest.nose_t.y),
            (start.tongue_op, rest.tongue_op),
        ] {
            assert!(close(a, b), "{a} != {b}");
        }
        // And the tongue does come out, with the head wiggling both ways.
        let blep: Vec<Pose> = (0..=70).map(|i| Pose::at(BLEP_START + 0.01 * i as f32)).collect();
        assert!(blep.iter().any(|p| p.tongue_op > 0.9));
        assert!(blep.iter().any(|p| p.tilt < -5.0) && blep.iter().any(|p| p.tilt > 5.0));
    }
}
