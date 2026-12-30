use eframe::egui;
struct A(std::time::Instant, Vec<f32>);
impl eframe::App for A {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let dt = ui.input(|i| i.unstable_dt);
        self.1.push(dt * 1000.0);
        ui.heading("Downdraft 0123456789 äöü 日本語");
        for i in 0..60 {
            ui.label(format!("row {i}"));
        }
        let t = self.0.elapsed().as_secs_f32();
        ui.painter().circle_filled(egui::pos2(300.0 + 200.0 * t.sin(), 200.0), 30.0, egui::Color32::GREEN);
        if t > 6.0 {
            self.1.sort_by(f32::total_cmp);
            let n = self.1.len();
            println!("frames {n} median {:.1} p99 {:.1} max {:.1}", self.1[n / 2], self.1[n * 99 / 100], self.1[n - 1]);
            std::process::exit(0);
        }
        ui.ctx().request_repaint();
    }
}
fn main() {
    let t = std::time::Instant::now();
    let o = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_decorations(false).with_inner_size([1120.0, 740.0]),
        ..Default::default()
    };
    eframe::run_native(
        "spike",
        o,
        Box::new(move |_| {
            println!("created after {:?}", t.elapsed());
            Ok(Box::new(A(std::time::Instant::now(), vec![])))
        }),
    )
    .unwrap();
}
