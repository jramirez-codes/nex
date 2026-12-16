//! The glass material: its optical parameters, the presets, and how they are packed into the
//! glass shader's uniforms.
//!
//! The parameters are a subset of rust-glass's `Material`
//! (<https://github.com/MasterKPG/rust-glass>, MIT OR Apache-2.0), with its preset values.

use egui::Color32;

/// The optical parameters of glass. Lengths are in points.
///
/// The surface is flat in the middle and curves down near its outline. Light passing through
/// the curved part bends towards the middle, so the edge shows the backdrop from further
/// inside. Start from a preset such as [`Material::REGULAR`] and change what you need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// How far the curved edge bends the backdrop towards the middle.
    pub refraction: f32,
    /// Width of the curved edge, measured inwards from the outline.
    pub depth: f32,
    /// Blur radius of the backdrop.
    pub blur: f32,
    /// Color saturation of the backdrop. 1 keeps it unchanged.
    pub saturation: f32,
    /// Strength of the bright edge that catches the light.
    pub rim: f32,
    /// Width of the bright edge.
    pub rim_width: f32,
    /// Separation of colors at the edge, as a fraction of the bend.
    pub dispersion: f32,
    /// Colored glass. The alpha is the strength of the color; transparent is clear glass.
    pub tint: Color32,
    /// Opacity of the drop shadow.
    pub shadow: f32,
    /// Blur radius of the drop shadow.
    pub shadow_radius: f32,
    /// Downward offset of the drop shadow.
    pub shadow_y: f32,
    /// 0 gives circular corners, 1 continuous (squircle) corners as on Apple platforms.
    pub corner_smoothing: f32,
    /// How present the glass is, from 0 (absent) to 1. It fades the whole element, shadow
    /// included. [`paint`](crate::paint) also multiplies in the painter's opacity.
    pub opacity: f32,
}

impl Material {
    /// Controls and bars. Readable over any content.
    pub const REGULAR: Material = Material {
        refraction: 17.0,
        depth: 13.0,
        blur: 4.2,
        saturation: 1.45,
        rim: 0.75,
        rim_width: 0.8,
        dispersion: 0.10,
        tint: Color32::TRANSPARENT,
        shadow: 0.16,
        shadow_radius: 16.0,
        shadow_y: 6.0,
        corner_smoothing: 1.0,
        opacity: 1.0,
    };

    /// Clear glass that stays transparent, for controls over photos and video.
    pub const CLEAR: Material =
        Material { refraction: 24.0, depth: 18.0, blur: 0.5, saturation: 1.25, rim: 0.85, dispersion: 0.20, ..Material::REGULAR };

    /// Menus, sheets, windows and panels: thicker, with a deeper shadow.
    pub const THICK: Material = Material {
        refraction: 34.0,
        depth: 26.0,
        blur: 11.0,
        saturation: 1.6,
        dispersion: 0.10,
        shadow: 0.26,
        shadow_radius: 34.0,
        shadow_y: 14.0,
        ..Material::REGULAR
    };

    /// Returns the material colored with `color`. Its alpha is the strength.
    pub const fn tinted(mut self, color: Color32) -> Self {
        self.tint = color;
        self
    }

    /// How far the drop shadow reaches past the glass's outline, in points. 0 without a
    /// shadow.
    pub fn shadow_margin(&self) -> f32 {
        if self.shadow <= 0.0 { 0.0 } else { self.shadow_radius.max(0.0) + self.shadow_y.abs() }
    }

    /// How far past the glass's outline the backdrop is read, in points: the bend or the
    /// blur, whichever reaches further, plus the shadow.
    pub fn margin(&self) -> f32 {
        self.refraction.abs().max(self.blur.max(0.0) * 3.0) + self.shadow_margin()
    }

    /// The material packed for the glass shader's `uniform vec4 u_params[4]`, with lengths
    /// in physical pixels (`ppp` is pixels per point). The layout, which `glass.frag` reads:
    ///
    /// - `[0]`: refraction, depth, dispersion, blur
    /// - `[1]`: saturation, rim, rim_width, opacity
    /// - `[2]`: tint as unmultiplied r, g, b, a in 0..1 (sRGB, like egui's framebuffer)
    /// - `[3]`: shadow, shadow_radius, shadow_y, corner_smoothing
    pub fn to_uniforms(&self, ppp: f32) -> [[f32; 4]; 4] {
        let [r, g, b, a] = self.tint.to_srgba_unmultiplied().map(|c| c as f32 / 255.0);
        [
            [self.refraction * ppp, self.depth * ppp, self.dispersion, self.blur * ppp],
            [self.saturation, self.rim, self.rim_width * ppp, self.opacity.clamp(0.0, 1.0)],
            [r, g, b, a],
            [self.shadow, self.shadow_radius * ppp, self.shadow_y * ppp, self.corner_smoothing.clamp(0.0, 1.0)],
        ]
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::REGULAR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_carry_rust_glass_values() {
        assert_eq!(Material::REGULAR.refraction, 17.0);
        assert_eq!(Material::REGULAR.blur, 4.2);
        assert_eq!(Material::CLEAR.blur, 0.5);
        assert_eq!(Material::THICK.shadow_radius, 34.0);
        assert_eq!(Material::CLEAR.rim_width, Material::REGULAR.rim_width);
        assert_eq!(Material::THICK.rim_width, Material::REGULAR.rim_width);
        assert_eq!(Material::default(), Material::REGULAR);
    }

    #[test]
    fn margins_cover_the_bend_the_blur_and_the_shadow() {
        let regular = Material::REGULAR;
        assert_eq!(regular.shadow_margin(), 22.0);
        assert_eq!(regular.margin(), 17.0 + 22.0);
        let blurry = Material { blur: 10.0, ..regular };
        assert_eq!(blurry.margin(), 30.0 + 22.0);
        let flat = Material { shadow: 0.0, ..regular };
        assert_eq!(flat.shadow_margin(), 0.0);
        assert_eq!(flat.margin(), 17.0);
    }

    #[test]
    fn uniforms_scale_lengths_only() {
        let m = Material::REGULAR.tinted(Color32::from_rgba_unmultiplied(255, 0, 0, 128));
        let [shape, look, tint, shadow] = m.to_uniforms(2.0);
        assert_eq!(shape, [m.refraction * 2.0, m.depth * 2.0, m.dispersion, m.blur * 2.0]);
        assert_eq!(look, [m.saturation, m.rim, m.rim_width * 2.0, 1.0]);
        for (got, want) in tint.into_iter().zip([1.0, 0.0, 0.0, 128.0 / 255.0]) {
            assert!((got - want).abs() < 0.005, "{tint:?}");
        }
        assert_eq!(shadow, [m.shadow, m.shadow_radius * 2.0, m.shadow_y * 2.0, 1.0]);
    }

    #[test]
    fn uniforms_clamp_opacity_and_smoothing() {
        let over = Material { opacity: 2.0, corner_smoothing: 2.0, ..Material::REGULAR }.to_uniforms(1.0);
        assert_eq!((over[1][3], over[3][3]), (1.0, 1.0));
        let under = Material { opacity: -1.0, corner_smoothing: -1.0, ..Material::REGULAR }.to_uniforms(1.0);
        assert_eq!((under[1][3], under[3][3]), (0.0, 0.0));
    }
}
