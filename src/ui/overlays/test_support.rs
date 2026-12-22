//! What the overlays' tests share: contexts with fonts to draw with, and the mouse.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, Pos2};

use crate::render::FONT_ICONS;
use crate::ui::surfaces::paint::UI_BOLD;

/// A plain context (no glass), with the bold UI family bound to the default fonts and the icon
/// font embedded.
pub(super) fn plain_ctx() -> egui::Context {
    let mut defs = FontDefinitions::default();
    let prop = defs.families[&FontFamily::Proportional].clone();
    defs.families.insert(FontFamily::Name(UI_BOLD.into()), prop);
    let font = include_bytes!("../../../assets/fonts/JetBrainsMonoNLNerdFontMono-Regular.ttf");
    defs.font_data.insert("nerd".into(), Arc::new(FontData::from_static(font)));
    defs.families.insert(FontFamily::Name(FONT_ICONS.into()), vec!["nerd".into()]);
    let ctx = egui::Context::default();
    ctx.set_fonts(defs);
    let _ = ctx.run(Default::default(), |_| {});
    ctx
}

/// A context with the fonts nex installs for the default settings.
pub(super) fn nex_fonts_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    let _ = ctx.run(Default::default(), |_| {});
    ctx
}

/// The primary button going down (`pressed`) or up at `pos`.
pub(super) fn press(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
}
