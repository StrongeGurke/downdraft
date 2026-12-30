//! Time the processor needs for one picture, with a list of 5000 downloads:
//! `cargo run --release -p downdraft-ui --example frames`

use downdraft_ui::{app::App, demo, draw};
use egui_kittest::Harness;
use std::time::Instant;

fn main() {
    for view in ["main", "island", "stats", "set-p2p", "search"] {
        let mut app = None::<App>;
        let mut h = Harness::builder().with_size([1600.0, 1000.0]).build_ui(move |ui| {
            let app = app.get_or_insert_with(|| {
                let mut app = demo::app(ui.ctx(), view, "en", "dark", Default::default());
                let first = app.items.values().next().cloned().unwrap();
                for id in 100..5100 {
                    app.items.insert(id, downdraft_engine::Item { id, added_at: id as i64, ..first.clone() });
                }
                app.changes += 1;
                app
            });
            draw(app, ui);
        });
        h.run_steps(20);
        let mut times: Vec<f64> = (0..300)
            .map(|_| {
                let start = Instant::now();
                h.step();
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{view:8} middle {:.2} ms, slowest of a hundred {:.2} ms", times[150], times[297]);
    }
}
