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
    /// The luminous body: white lifted into the face, as an alpha from 0 to 1 (about 0.06 to
    /// 0.10 reads as glass over dark content). 0 adds nothing.
    pub body: f32,
    /// A soft glow inside the outline, from 0 to 1. 0 adds nothing.
    pub glow: f32,
    /// The specular top highlight: a vertical white gradient, strongest at the top edge, as
    /// an alpha from 0 to 1. 0 adds nothing.
    pub highlight: f32,
    /// How far down the highlight reaches before it is gone, as a fraction of the height.
    pub highlight_height: f32,
    /// The rim's strength on the side away from the light (bottom right) against the lit side
    /// (top left): 1 lights both alike, lower gives the two-tone rim.
    pub rim_far: f32,
    /// How much the backdrop is magnified, about the glass's center: 1 leaves it as it is.
    pub magnify: f32,
    /// Only the curved edge (the `depth` band inside the outline) and the rim are drawn;
    /// further in, the glass leaves the pixels as they are. Painted over content (a pane's
    /// text), it bends that content at the edge like a lens, without covering the middle.
    pub edge_only: bool,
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
        body: 0.0,
        glow: 0.0,
        highlight: 0.0,
        highlight_height: 0.3,
        rim_far: 1.0,
        magnify: 1.0,
        edge_only: false,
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

    /// Pane glass, drawn by [`panel`](crate::panel) with no backdrop sampling: a dark tint
    /// that keeps text readable, a faint body, a glossy top highlight gone by 30% of the
    /// height, a two-tone rim and a soft shadow. Over the OS's blur of the wallpaper.
    pub const PANEL: Material = Material {
        tint: Color32::from_black_alpha(150),
        rim: 0.5,
        body: 0.04,
        highlight: 0.08,
        highlight_height: 0.3,
        rim_far: 0.35,
        shadow: 0.22,
        shadow_radius: 18.0,
        shadow_y: 4.0,
        ..Material::REGULAR
    };

    /// Controls and bars over panes and terminal text (tabs, the sidebar pill, toasts):
    /// thinner and clearer than [`Material::PANEL`], with a luminous body, a tight specular
    /// highlight and a two-tone rim, so it reads as glass over dark content.
    pub const CONTROL: Material = Material {
        tint: Color32::from_black_alpha(40),
        body: 0.08,
        glow: 0.15,
        highlight: 0.18,
        highlight_height: 0.5,
        rim_far: 0.45,
        ..Material::REGULAR
    };

    /// A round lens (the keyboard button): more magnification and refraction, so what is
    /// under it visibly bends, and a body of its own. Little blur, so the bent text stays legible.
    pub const LENS: Material = Material { refraction: 26.0, depth: 20.0, magnify: 1.22, blur: 1.2, dispersion: 0.16, ..Material::CONTROL };

    /// Alerts, dialogs and popups: [`Material::THICK`] with the luminous body, highlight and
    /// two-tone rim of [`Material::CONTROL`].
    pub const SHEET: Material = Material { body: 0.06, glow: 0.12, highlight: 0.12, highlight_height: 0.25, rim_far: 0.45, ..Material::THICK };

    /// The glass edge of a pane, painted over its content ([`Material::edge_only`]): it bends
    /// the content near the outline, splits its colors a little and lights the rim, and leaves
    /// the middle untouched (no tint, blur or body, so the text stays sharp). Goes with a
    /// [`Material::PANEL`] face under the content.
    pub const PANE_EDGE: Material = Material {
        refraction: 10.0,
        depth: 14.0,
        blur: 0.0,
        saturation: 1.0,
        rim: 1.3,
        rim_width: 1.0,
        dispersion: 0.12,
        tint: Color32::TRANSPARENT,
        shadow: 0.0,
        body: 0.0,
        glow: 0.12,
        highlight: 0.0,
        rim_far: 0.4,
        edge_only: true,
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

    /// The material packed for the glass shader's `uniform vec4 u_params[6]`, with lengths
    /// in physical pixels (`ppp` is pixels per point). The layout, which `glass.frag` reads:
    ///
    /// - `[0]`: refraction, depth, dispersion, blur
    /// - `[1]`: saturation, rim, rim_width, opacity
    /// - `[2]`: tint as unmultiplied r, g, b, a in 0..1 (sRGB, like egui's framebuffer)
    /// - `[3]`: shadow, shadow_radius, shadow_y, corner_smoothing
    /// - `[4]`: body, glow, highlight, highlight_height (all 0..1)
    /// - `[5]`: rim_far (0..1), magnify (at least 1), edge_only (1 or 0), 0
    pub fn to_uniforms(&self, ppp: f32) -> [[f32; 4]; 6] {
        let [r, g, b, a] = self.tint.to_srgba_unmultiplied().map(|c| c as f32 / 255.0);
        [
            [self.refraction * ppp, self.depth * ppp, self.dispersion, self.blur * ppp],
            [self.saturation, self.rim, self.rim_width * ppp, self.opacity.clamp(0.0, 1.0)],
            [r, g, b, a],
            [self.shadow, self.shadow_radius * ppp, self.shadow_y * ppp, self.corner_smoothing.clamp(0.0, 1.0)],
            [self.body.clamp(0.0, 1.0), self.glow.clamp(0.0, 1.0), self.highlight.clamp(0.0, 1.0), self.highlight_height.clamp(0.0, 1.0)],
            [self.rim_far.clamp(0.0, 1.0), self.magnify.max(1.0), if self.edge_only { 1.0 } else { 0.0 }, 0.0],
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
        let [shape, look, tint, shadow, light, lens] = m.to_uniforms(2.0);
        assert_eq!(shape, [m.refraction * 2.0, m.depth * 2.0, m.dispersion, m.blur * 2.0]);
        assert_eq!(look, [m.saturation, m.rim, m.rim_width * 2.0, 1.0]);
        for (got, want) in tint.into_iter().zip([1.0, 0.0, 0.0, 128.0 / 255.0]) {
            assert!((got - want).abs() < 0.005, "{tint:?}");
        }
        assert_eq!(shadow, [m.shadow, m.shadow_radius * 2.0, m.shadow_y * 2.0, 1.0]);
        assert_eq!(light, [0.0, 0.0, 0.0, 0.3]);
        assert_eq!(lens, [1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn uniforms_clamp_opacity_and_smoothing() {
        let over = Material { opacity: 2.0, corner_smoothing: 2.0, ..Material::REGULAR }.to_uniforms(1.0);
        assert_eq!((over[1][3], over[3][3]), (1.0, 1.0));
        let under = Material { opacity: -1.0, corner_smoothing: -1.0, ..Material::REGULAR }.to_uniforms(1.0);
        assert_eq!((under[1][3], under[3][3]), (0.0, 0.0));
    }

    #[test]
    fn glass_presets_keep_their_roles() {
        let (panel, control, lens, sheet) = (Material::PANEL, Material::CONTROL, Material::LENS, Material::SHEET);
        assert!(control.tint.a() < panel.tint.a());
        assert!(lens.magnify > 1.0);
        assert!(lens.refraction > control.refraction);
        assert!(control.body > 0.0);
        for preset in [panel, control, lens, sheet] {
            assert!(preset.rim_far < 1.0 && preset.highlight > 0.0, "{preset:?}");
        }
    }
}
