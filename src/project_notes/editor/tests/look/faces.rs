//! Fonts to measure a note in: the system's, and made-up ones whose metrics are those other systems
//! have, so that what only shows with a Mac's fonts fails everywhere.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

use crate::render::{FONT_BOLD, FONT_BOLD_ITALIC, FONT_ICONS, FONT_ITALIC, FONT_REGULAR};
use crate::ui::surfaces::paint::UI_BOLD;

/// A font's ascent, descent and line gap, in ems.
type Metrics = [f32; 3];

/// What the made-up fonts are called, and the metrics of their regular and bold faces.
const MADE_UP: [(&str, Metrics, Metrics); 4] = [
    // At 16 px the regular's baseline rounds down and the bold's up, as on macOS's CI.
    ("a slightly taller bold", [0.905, -0.212, 0.033], [0.92, -0.212, 0.033]),
    ("a much taller bold", [0.952, -0.213, 0.028], [1.05, -0.217, 0.029]),
    ("a shorter bold", [1.069, -0.293, 0.0], [0.93, -0.24, 0.0]),
    ("a low ascent", [0.77, -0.23, 0.0], [0.77, -0.23, 0.0]),
];

/// Each font's name, and its definitions: `None` for the system's own.
pub(super) fn faces() -> Vec<(&'static str, Option<FontDefinitions>)> {
    let made_up = MADE_UP.into_iter().map(|(name, regular, bold)| (name, Some(definitions(regular, bold))));
    [("the system's font", None)].into_iter().chain(made_up).collect()
}

fn definitions(regular: Metrics, bold: Metrics) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mono = defs.families[&FontFamily::Monospace].clone();
    for family in [FONT_REGULAR, FONT_BOLD, FONT_ITALIC, FONT_BOLD_ITALIC, FONT_ICONS] {
        defs.families.insert(FontFamily::Name(family.into()), mono.clone());
    }
    let base = defs.families[&FontFamily::Proportional].clone();
    let font = defs.font_data[&base[0]].font.to_vec();
    for (key, family, metrics) in [("regular", FontFamily::Proportional, regular), ("bold", FontFamily::Name(UI_BOLD.into()), bold)] {
        defs.font_data.insert(key.into(), Arc::new(FontData::from_owned(with_metrics(font.clone(), metrics))));
        defs.families.insert(family, std::iter::once(key.to_owned()).chain(base.iter().cloned()).collect());
    }
    defs
}

/// The TrueType `font` with other metrics, in both of the tables they are read from.
fn with_metrics(mut font: Vec<u8>, metrics: Metrics) -> Vec<u8> {
    let u16_at = |font: &[u8], at: usize| u16::from_be_bytes([font[at], font[at + 1]]);
    let table = |font: &[u8], tag: &[u8; 4]| {
        let entry = (0..usize::from(u16_at(font, 4))).map(|i| 12 + 16 * i).find(|&e| &font[e..e + 4] == tag).expect("the table");
        u32::from_be_bytes([font[entry + 8], font[entry + 9], font[entry + 10], font[entry + 11]]) as usize
    };
    let em = f32::from(u16_at(&font, table(&font, b"head") + 18));
    for at in [table(&font, b"hhea") + 4, table(&font, b"OS/2") + 68] {
        for (i, m) in metrics.iter().enumerate() {
            let units = (m * em).round() as i16;
            font[at + 2 * i..at + 2 * i + 2].copy_from_slice(&units.to_be_bytes());
        }
    }
    font
}
