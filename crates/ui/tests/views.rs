//! Lays out every view in both languages, without a graphics card. Finds
//! missing texts, crashes and fields that screen readers cannot name.

use downdraft_ui::{app::App, demo, draw, protocol::Ask};
use eframe::egui::{self, accesskit::Role, Event, Key};
use egui_kittest::{kittest::Queryable, Harness};
use std::{cell::RefCell, rc::Rc};

fn open(view: &'static str, language: &'static str, size: [f32; 2]) -> (Harness<'static>, Rc<RefCell<Vec<Ask>>>) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (mut app, log) = (None::<App>, asked.clone());
    let mut h = Harness::builder().with_size(size).build_ui(move |ui| {
        let app = app.get_or_insert_with(|| demo::app(ui.ctx(), view, language, "dark", log.clone()));
        draw(app, ui);
    });
    h.run_steps(6);
    (h, asked)
}

#[test]
fn every_view_works_in_every_size() {
    for language in ["en", "de"] {
        for view in demo::VIEWS {
            for size in [[1120.0, 740.0], [780.0, 520.0]] {
                open(view, language, size);
            }
        }
    }
}

#[test]
fn adds_a_download() {
    let (mut h, asked) = open("main", "en", [1120.0, 740.0]);
    h.get_by_label("Add download").click();
    h.run_steps(4);
    h.event(Event::Text("https://files.example.org/video.mp4".into()));
    h.run_steps(2);
    // The address is only looked at when typing has stopped.
    std::thread::sleep(std::time::Duration::from_millis(350));
    h.run_steps(6);
    h.get_by_role_and_label(Role::Button, "Download").click();
    h.run_steps(4);
    let asked = asked.borrow();
    let added =
        asked.iter().find_map(|a| if let Ask::Add { downloads, start } = a { Some((downloads.clone(), *start)) } else { None });
    let (downloads, start) = added.expect("nothing was added");
    assert!(start);
    assert_eq!(downloads.iter().map(|d| d.url.as_str()).collect::<Vec<_>>(), ["https://files.example.org/video.mp4"]);
}

#[test]
fn settings_change_and_escape_closes() {
    let (mut h, asked) = open("set-p2p", "en", [1120.0, 740.0]);
    h.get_by_label("Show countries of peers").click();
    h.run_steps(4);
    let flags = asked.borrow().iter().rev().find_map(|a| {
        if let Ask::SetSettings { settings } = a {
            Some(settings.torrent.flags)
        } else {
            None
        }
    });
    assert_eq!(flags, Some(false));
    h.key_press(Key::Escape);
    h.run_steps(60);
    assert!(h.query_by_label("Show countries of peers").is_none());
}

#[test]
fn a_click_beside_a_dialog_does_not_cover_it() {
    let (mut h, asked) = open("add", "en", [1120.0, 740.0]);
    for pos in [egui::pos2(60.0, 500.0), egui::pos2(1100.0, 700.0)] {
        h.event(Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        }
        h.run_steps(3);
    }
    h.get_by_role_and_label(Role::Button, "Download").click();
    h.run_steps(4);
    assert!(asked.borrow().iter().any(|a| matches!(a, Ask::Add { .. })));
}

#[test]
fn settings_search_leads_to_the_setting() {
    let (mut h, asked) = open("set-general", "en", [1120.0, 740.0]);
    h.get_by_role_and_label(Role::TextInput, "Search settings").click();
    h.run_steps(3);
    h.event(Event::Text("countries of peers".into()));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Show countries of peers").click();
    h.run_steps(8);
    h.get_by_role_and_label(Role::CheckBox, "Show countries of peers").click();
    h.run_steps(4);
    assert!(asked.borrow().iter().any(|a| matches!(a, Ask::SetSettings { settings } if !settings.torrent.flags)));
}
