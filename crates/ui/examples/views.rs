//! Pictures of the window: `cargo run -p downdraft-ui --example views -- <folder> [language] [theme] [scale] [views]`

use downdraft_ui::{demo, draw};
use eframe::egui;
use egui_kittest::Harness;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |n: usize, d: &str| a.get(n).cloned().unwrap_or_else(|| d.into());
    let (folder, language, theme, scale) = (get(0, "."), get(1, "en"), get(2, "dark"), get(3, "1").parse::<f32>().unwrap());
    let some = get(4, "");
    for view in demo::VIEWS {
        if !some.is_empty() && !some.split(',').any(|v| v == view) {
            continue;
        }
        let mut app = None;
        let (l, t) = (language.clone(), theme.clone());
        let mut h =
            Harness::builder().with_size([1120.0, 740.0]).with_pixels_per_point(scale).with_max_steps(200).wgpu().build_ui(
                move |ui| {
                    let app = app.get_or_insert_with(|| demo::app(ui.ctx(), view, &l, &t, Default::default()));
                    // The test window has a margin that the real one does not have.
                    let full = ui.ctx().content_rect();
                    draw(app, &mut ui.new_child(egui::UiBuilder::new().max_rect(full)));
                },
            );
        for _ in 0..12 {
            h.step();
        }
        let file = format!("{folder}/{language}-{theme}-{view}.png");
        h.render().unwrap().save(&file).unwrap();
        println!("{file}");
    }
}
