//! STUB: replaced by the demo (a moving backdrop, a draggable glass shape and sliders).

fn main() -> eframe::Result {
    eframe::run_simple_native("egui-glass demo", eframe::NativeOptions::default(), |ctx, _frame| {
        egui::CentralPanel::default().show(ctx, |ui| ui.label("egui-glass"));
    })
}
