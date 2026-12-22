//! RGBA images on the CPU: the OS's blur and compositing, and PNG writing.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use crate::Result;

/// RGBA pixels, top row first.
pub(crate) struct Image {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgba: Vec<u8>,
}

impl Image {
    pub(crate) fn filled(width: usize, height: usize, color: [u8; 3]) -> Self {
        let [r, g, b] = color;
        Self { width, height, rgba: [r, g, b, 255].repeat(width * height) }
    }

    /// GL reads bottom row first.
    pub(crate) fn flip_rows(&mut self) {
        let row = self.width * 4;
        for y in 0..self.height / 2 {
            let (top, bottom) = self.rgba.split_at_mut((self.height - 1 - y) * row);
            top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
        }
    }

    /// Mixes `color` into the pixel at (x, y) by `alpha` (0..1); outside the image, nothing.
    pub(crate) fn mix(&mut self, x: i64, y: i64, color: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        for (old, new) in self.rgba[at..at + 3].iter_mut().zip(color) {
            *old = (*old as f32 + (new as f32 - *old as f32) * alpha.clamp(0.0, 1.0)).round() as u8;
        }
    }
}

/// Averages each pixel with `radius` neighbours either side along one axis: `count` lines of
/// `len` pixels, `line` pixels apart, their pixels `step` apart. Edges repeat.
fn box_pass(src: &[u8], dst: &mut [u8], [count, len, line, step]: [usize; 4], radius: usize) {
    let window = (2 * radius + 1) as u32;
    for n in 0..count {
        for c in 0..4 {
            let at = |i: usize| (n * line + i.min(len - 1) * step) * 4 + c;
            let mut sum: u32 = (0..=2 * radius).map(|i| src[at(i.saturating_sub(radius))] as u32).sum();
            for i in 0..len {
                dst[at(i)] = ((sum + window / 2) / window) as u8;
                sum += src[at(i + radius + 1)] as u32;
                sum -= src[at(i.saturating_sub(radius))] as u32;
            }
        }
    }
}

/// The OS's blur: three box blurs, close to a Gaussian.
pub(crate) fn box_blur(image: &mut Image, radius: usize) {
    let (w, h) = (image.width, image.height);
    let mut other = image.rgba.clone();
    for _ in 0..3 {
        box_pass(&image.rgba, &mut other, [h, w, w, 1], radius);
        box_pass(&other, &mut image.rgba, [w, h, 1, w], radius);
    }
}

/// The premultiplied `window` over the opaque `wallpaper`, as the OS shows a see-through
/// window.
pub(crate) fn over(window: &Image, wallpaper: &mut Image) {
    for (top, under) in window.rgba.chunks_exact(4).zip(wallpaper.rgba.chunks_exact_mut(4)) {
        let through = 255 - top[3] as u32;
        for c in 0..3 {
            under[c] = (top[c] as u32 + (under[c] as u32 * through + 127) / 255).min(255) as u8;
        }
        under[3] = 255;
    }
}

pub(crate) fn write_png(path: &Path, image: &Image) -> Result<()> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.rgba)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurring_one_color_changes_nothing() {
        let mut image = Image::filled(37, 23, [200, 90, 17]);
        let before = image.rgba.clone();
        box_blur(&mut image, 9);
        assert_eq!(image.rgba, before);
    }

    #[test]
    fn blur_spreads_a_dot() {
        let mut image = Image::filled(21, 21, [0; 3]);
        image.mix(10, 10, [255; 3], 1.0);
        box_blur(&mut image, 2);
        let at = |x: usize, y: usize| image.rgba[(y * 21 + x) * 4];
        assert!(at(10, 10) < 255 && at(12, 10) > 0 && at(10, 12) > 0);
        assert_eq!(at(0, 0), 0);
    }

    #[test]
    fn over_keeps_opaque_pixels_and_shows_through_clear_ones() {
        let window = Image { width: 2, height: 1, rgba: vec![10, 20, 30, 255, 0, 0, 0, 0] };
        let mut wallpaper = Image::filled(2, 1, [100, 150, 200]);
        over(&window, &mut wallpaper);
        assert_eq!(wallpaper.rgba, [10, 20, 30, 255, 100, 150, 200, 255]);
    }

    #[test]
    fn rows_flip() {
        let mut image = Image { width: 1, height: 3, rgba: vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3] };
        image.flip_rows();
        assert_eq!(image.rgba, [3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1]);
    }
}
