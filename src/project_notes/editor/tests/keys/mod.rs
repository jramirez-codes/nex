//! What the editor's own shortcuts do: `find` (Ctrl+F), `formatting` (Ctrl+B, I, K and Enter, a
//! pasted URL) and `moving` (Alt+Up and Down); and `closing_fences`, the fence typing one adds.

mod closing_fences;
mod find;
mod formatting;
mod moving;

use egui::Modifiers;

/// Alt (Option on macOS) alone.
const ALT: Modifiers = Modifiers { alt: true, ..Modifiers::NONE };
