//! The shader sources and the `#version` line they get on the driver at hand.

use egui_glow::ShaderVersion;

/// The shaders, without their `#version` line (see [`version_line`]).
pub(super) const QUAD_VERT: &str = include_str!("shaders/quad.vert");
pub(super) const BLUR_FRAG: &str = include_str!("shaders/blur.frag");
pub(super) const GLASS_FRAG: &str = include_str!("shaders/glass.frag");

/// The `#version` line the shaders get for `version`, on a driver whose
/// `SHADING_LANGUAGE_VERSION` is `glsl`; `None` where glass can't draw (GLES 2, GL 2.1).
pub(super) fn version_line(version: ShaderVersion, glsl: &str) -> Option<&'static str> {
    match version {
        ShaderVersion::Es300 => Some("#version 300 es\n"),
        // egui_glow calls everything from GLSL 1.40 up `Gl140`. The shaders are valid 1.40.
        ShaderVersion::Gl140 => Some(match glsl_version(glsl) {
            Some(v) if v >= (3, 30) => "#version 330 core\n",
            Some(v) if v >= (1, 50) => "#version 150\n",
            _ => "#version 140\n",
        }),
        ShaderVersion::Es100 | ShaderVersion::Gl120 => None,
    }
}

/// The major and minor version in a `SHADING_LANGUAGE_VERSION` string, such as
/// `"4.60 NVIDIA"` or `"OpenGL ES GLSL ES 3.00"`.
fn glsl_version(s: &str) -> Option<(u32, u32)> {
    let from = &s[s.find(|c: char| c.is_ascii_digit())?..];
    let (major, rest) = from.split_once('.')?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    Some((major.parse().ok()?, rest[..end].parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glsl_versions_are_read_from_driver_strings() {
        assert_eq!(glsl_version("4.60 NVIDIA"), Some((4, 60)));
        assert_eq!(glsl_version("1.50"), Some((1, 50)));
        assert_eq!(glsl_version("3.30 - Build 31.0"), Some((3, 30)));
        assert_eq!(glsl_version("OpenGL ES GLSL ES 3.00"), Some((3, 0)));
        assert_eq!(glsl_version("4.10"), Some((4, 10)));
        assert_eq!(glsl_version(""), None);
    }

    #[test]
    fn version_lines() {
        let line = |v, glsl| version_line(v, glsl);
        assert_eq!(line(ShaderVersion::Es300, "OpenGL ES GLSL ES 3.00"), Some("#version 300 es\n"));
        assert_eq!(line(ShaderVersion::Gl140, "1.40"), Some("#version 140\n"));
        assert_eq!(line(ShaderVersion::Gl140, "1.50"), Some("#version 150\n"));
        assert_eq!(line(ShaderVersion::Gl140, "3.30"), Some("#version 330 core\n"));
        assert_eq!(line(ShaderVersion::Gl140, "4.60 NVIDIA"), Some("#version 330 core\n"));
        assert_eq!(line(ShaderVersion::Es100, "OpenGL ES GLSL ES 1.00"), None);
        assert_eq!(line(ShaderVersion::Gl120, "1.20"), None);
    }
}
