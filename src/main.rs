//! HugoDesk RS: a standalone, cross-platform local CMS for Hugo sites.
//! Desktop (Windows/macOS/Linux), iPad and Android — see MOBILE.md for packaging.

use hugodesk::app::App;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([420.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HugoDesk | Your local CMS",
        options,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
