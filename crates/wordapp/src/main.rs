//! Native desktop entry point for Word Lattice.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    use eframe::egui;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Word Lattice")
            .with_inner_size([1240.0, 860.0])
            .with_min_inner_size([380.0, 560.0]),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Word Lattice",
        options,
        Box::new(|cc| Ok(Box::new(wordapp::WordApp::new(cc)))),
    )
}
