//! The stand-in wallpapers the see-through window is put over.

use crate::image::Image;

/// A diagonal gradient with large soft blobs of saturated color.
pub(crate) fn colorful(width: usize, height: usize) -> Image {
    /// Center (fractions of the image), radius (fraction of the longer side) and color.
    const BLOBS: [([f32; 2], f32, [f32; 3]); 7] = [
        ([0.15, 0.20], 0.34, [235.0, 40.0, 160.0]),
        ([0.80, 0.15], 0.30, [255.0, 140.0, 20.0]),
        ([0.55, 0.45], 0.28, [0.0, 190.0, 180.0]),
        ([0.20, 0.80], 0.34, [30.0, 90.0, 240.0]),
        ([0.85, 0.75], 0.32, [250.0, 215.0, 40.0]),
        ([0.50, 0.95], 0.24, [230.0, 50.0, 140.0]),
        ([0.05, 0.50], 0.20, [0.0, 200.0, 210.0]),
    ];
    let mut image = Image::filled(width, height, [0; 3]);
    let long = width.max(height) as f32;
    for (i, pixel) in image.rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % width) as f32, (i / width) as f32);
        let t = (x / width as f32 + y / height as f32) * 0.5;
        let (from, to) = ([50.0, 20.0, 110.0], [20.0, 130.0, 170.0]);
        let mut color: [f32; 3] = std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t);
        for (center, radius, blob) in BLOBS {
            let d = (x - center[0] * width as f32).hypot(y - center[1] * height as f32) / (radius * long);
            // Solid in the middle, gone at the radius.
            let s = ((1.0 - d) * 1.6).clamp(0.0, 1.0);
            let a = s * s * (3.0 - 2.0 * s);
            for (value, target) in color.iter_mut().zip(blob) {
                *value += (target - *value) * a;
            }
        }
        for (out, value) in pixel.iter_mut().zip(color) {
            *out = value.round() as u8;
        }
    }
    image
}

/// A xorshift generator, so the wallpaper is the same every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// A dark base under many small bright shapes: the worst case for reading text over it.
pub(crate) fn dark_busy(width: usize, height: usize) -> Image {
    /// One shape is drawn for every this many pixels of the image.
    const PIXELS_PER_SHAPE: usize = 1400;
    const COLORS: [[u8; 3]; 6] = [[255, 255, 255], [255, 80, 80], [90, 255, 130], [80, 190, 255], [255, 220, 60], [240, 100, 255]];
    let mut image = Image::filled(width, height, [14, 14, 20]);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..width * height / PIXELS_PER_SHAPE {
        let (x, y) = (rng.below(width) as i64, rng.below(height) as i64);
        let color = COLORS[rng.below(COLORS.len())];
        match rng.below(3) {
            // A thin line.
            0 => {
                let (dx, dy) = (rng.below(3) as i64 - 1, rng.below(2) as i64);
                let (dx, dy) = if dx == 0 && dy == 0 { (1, 0) } else { (dx, dy) };
                for i in 0..10 + rng.below(40) as i64 {
                    image.mix(x + i * dx, y + i * dy, color, 1.0);
                }
            }
            // A dot.
            1 => {
                let r = 2 + rng.below(4) as i64;
                for oy in -r..=r {
                    for ox in -r..=r {
                        if ox * ox + oy * oy <= r * r {
                            image.mix(x + ox, y + oy, color, 1.0);
                        }
                    }
                }
            }
            // A small rectangle.
            _ => {
                let (w, h) = (3 + rng.below(14) as i64, 3 + rng.below(10) as i64);
                for oy in 0..h {
                    for ox in 0..w {
                        image.mix(x + ox, y + oy, color, 1.0);
                    }
                }
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpapers_are_the_same_every_time() {
        for make in [colorful, dark_busy] {
            assert_eq!(make(160, 100).rgba, make(160, 100).rgba);
        }
    }
}
