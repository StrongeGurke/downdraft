//! The window of Downdraft, drawn natively. It runs as a process of its own
//! that talks to the program behind it over pipes. When it is closed nothing
//! of it stays in memory.

mod add;
pub mod app;
mod art;
mod cloud;
pub mod demo;
mod dialogs;
mod icons;
mod island;
mod list;
pub mod protocol;
mod search;
mod settings;
mod shell;
mod stats;
mod taskbar;
pub mod text;
mod theme;
mod widgets;

use app::{App, Link};
use eframe::{egui, egui_wgpu};
use protocol::{Ask, Line, Request};
use std::{
    io::{BufRead, BufWriter, Write},
    sync::mpsc,
};

/// Draws everything. Also used for pictures and tests.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    app.receive();
    app.sample();
    shell::input(app, &ctx);
    if app.ready {
        shell::show(app, ui);
        dialogs::show(app, &ctx);
        island::show(app, &ctx);
        shell::drop_hint(app, &ctx);
    }
    shell::edges(&ctx);
    for f in std::mem::take(&mut app.later) {
        f(app);
        ctx.request_repaint();
    }
}

struct Window {
    app: App,
    focused: bool,
    /// Where the window is when it does not fill the screen.
    normal: Option<egui::Rect>,
    closing: bool,
    shown: bool,
    taskbar: taskbar::Taskbar,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        draw(&mut self.app, ui);
        let focused = ui.input(|i| i.focused);
        if focused != self.focused {
            self.focused = focused;
            self.app.run(Ask::Focus { on: focused });
        }
        if self.app.ready && !self.shown {
            // Never shows an empty window.
            self.shown = true;
            self.taskbar.prepare(frame);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            self.app.run(Ask::Ready);
        }
        let v = ui.input(|i| i.viewport().clone());
        let maximized = v.maximized.unwrap_or(false);
        if !maximized && v.minimized != Some(true) {
            if let (Some(o), Some(i)) = (v.outer_rect, v.inner_rect) {
                self.normal = Some(egui::Rect::from_min_size(o.min, i.size()));
            }
        }
        if v.close_requested() && !std::mem::replace(&mut self.closing, true) {
            let place =
                self.normal.map(|r| format!("{},{},{},{},{}", r.left(), r.top(), r.width(), r.height(), u8::from(maximized)));
            self.app.run(Ask::Closing { place });
        }
        self.taskbar.show(self.app.progress());
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        self.app.background()
    }
}

/// Runs until the window is closed.
pub fn run() {
    let (tx, rx) = mpsc::channel();
    let mut out = BufWriter::new(std::io::stdout());
    let send = move |r: &Request| {
        // Without the program behind it there is nobody left to tell.
        let _ = serde_json::to_writer(&mut out, r)
            .map_err(drop)
            .and_then(|()| out.write_all(b"\n").and_then(|()| out.flush()).map_err(drop));
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../src-tauri/icons/128x128.png")).unwrap_or_default();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Downdraft")
        .with_app_id("io.github.strongegurke.downdraft")
        .with_icon(icon)
        .with_decorations(false)
        .with_visible(false)
        .with_min_inner_size([780.0, 520.0]);
    let viewport = place().map_or(viewport.clone().with_inner_size([1120.0, 740.0]), |(x, y, w, h, max)| {
        viewport.with_position([x, y]).with_inner_size([w, h]).with_maximized(max)
    });
    let mut options = eframe::NativeOptions { viewport, centered: place().is_none(), ..Default::default() };
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // A few rectangles and letters need neither the big graphics card nor
        // large reserves of memory.
        setup.power_preference = wgpu::PowerPreference::LowPower;
        let usual = setup.device_descriptor.clone();
        setup.device_descriptor =
            std::sync::Arc::new(move |a| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..usual(a) });
    }
    let make = move |cc: &eframe::CreationContext| {
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Ok(l) = serde_json::from_str::<Line>(&line) {
                    let _ = tx.send(l);
                    ctx.request_repaint();
                }
            }
            // The program behind the window has ended.
            let _ = tx.send(Line::Close);
            ctx.request_repaint();
        });
        let app = App::new(&cc.egui_ctx, Link::new(Box::new(send), rx));
        Ok(Box::new(Window {
            app,
            focused: false,
            normal: None,
            closing: false,
            shown: false,
            taskbar: taskbar::Taskbar::default(),
        }) as Box<dyn eframe::App>)
    };
    if let Err(e) = eframe::run_native("Downdraft", options, Box::new(make)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Where the window was the last time, as `--place=x,y,width,height,maximized`.
fn place() -> Option<(f32, f32, f32, f32, bool)> {
    let text = std::env::args().find_map(|a| a.strip_prefix("--place=").map(str::to_owned))?;
    let n: Vec<f32> = text.split(',').filter_map(|v| v.parse().ok()).collect();
    match n[..] {
        [x, y, w, h, m] if w > 300.0 && h > 200.0 => Some((x, y, w, h, m > 0.0)),
        _ => None,
    }
}
