//! The frame of all dialogs and the small ones among them.

use crate::{
    add,
    app::{App, Dialog, Tone},
    cloud, history, island,
    protocol::Ask,
    settings, stats,
    text::{failure, t, tf},
    theme::{bold, mix},
    widgets::{self, button, icon_button, Look},
};
use downdraft_engine::*;
use eframe::egui::{self, emath::TSTransform, pos2, vec2, Align, Color32, Frame, Id, Layout, Margin, Order, Sense, Stroke, Ui};
use std::time::{Duration, Instant};

/// How far a dialog has come out of the island.
#[derive(Default)]
pub struct Motion {
    at: f32,
    since: Option<Instant>,
    leaving: bool,
}

const IN: f32 = 0.34;
const OUT: f32 = 0.15;

impl Motion {
    pub fn at(&self) -> f32 {
        self.at
    }

    pub fn start(&mut self) {
        // One dialog after the other does not start again from the island.
        if self.since.is_none() || self.leaving {
            *self = Self { at: 0.0, since: Some(Instant::now()), leaving: false };
        }
    }

    pub fn leave(&mut self) {
        if !self.leaving {
            (self.since, self.leaving) = (Some(Instant::now()), true);
        }
    }

    fn step(&mut self, still: bool) -> bool {
        let time = self.since.map_or(9.0, |s| s.elapsed().as_secs_f32());
        let length = if self.leaving { OUT } else { IN };
        let x = if still { 1.0 } else { (time / length).min(1.0) };
        self.at = if self.leaving {
            1.0 - x
        } else {
            // Settles with a hint of overshoot.
            1.0 - (-7.0 * x).exp() * (6.0 * x).cos() * (1.0 - x)
        };
        x < 1.0
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if app.dialog.is_none() {
        app.motion.since = None;
    } else {
        let still = app.settings.effects == "off" || app.demo;
        if app.motion.step(still) {
            ctx.request_repaint();
        } else if app.motion.leaving {
            app.dialog = None;
            app.motion = Motion::default();
            ctx.request_repaint();
        }
    }
    if let Some(mut d) = app.dialog.take() {
        let before = app.motion.since;
        one(app, ctx, &mut d);
        // A dialog may have opened another one in its place.
        if app.dialog.is_none() {
            app.dialog = Some(d);
        } else if app.motion.since == before {
            app.motion.leaving = false;
        }
    }
    if app.asking.is_some() {
        consent(app, ctx);
    }
}

fn one(app: &mut App, ctx: &egui::Context, d: &mut Dialog) {
    match d {
        Dialog::Add(s) => add::show(app, ctx, s),
        Dialog::Settings(s) => settings::show(app, ctx, s),
        Dialog::Setup(s) => settings::setup(app, ctx, s),
        Dialog::Stats(s) => stats::show(app, ctx, s),
        Dialog::History(s) => history::show(app, ctx, s),
        Dialog::ClearHistory => {
            if confirm(app, ctx, t("clearHistory"), t("clearHistoryBody"), t("clearHistory")) {
                app.run(Ask::ClearHistory);
            }
        }
        Dialog::Tags { ids, text } => {
            let th = app.th;
            let mut go = false;
            let end = modal(app, ctx, t("tags"), 430.0, |ui| {
                body(ui, |ui| {
                    let r = widgets::input(ui, text, t("tagsHint"));
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                foot(ui, |ui| go |= button(ui, &th, "", t("save"), Look::Main).clicked());
            });
            if go {
                let tags = text.split(',').map(str::trim).filter(|x| !x.is_empty()).map(Into::into).collect();
                app.run(Ask::SetTags { ids: ids.clone(), tags });
            }
            if go || end {
                app.close();
            }
        }
        Dialog::Import { text, preview, password } => {
            let p = preview;
            let counts = [p.queues, p.accounts, p.servers, p.indexers, p.categories, p.presets].map(|n| n.to_string());
            let mut explain = tf("importBody", &counts.each_ref().map(String::as_str));
            if !p.changes.is_empty() {
                explain = format!("{explain}\n{}", tf("importChanges", &[&p.changes.join(", ")]));
            }
            explain = format!("{explain}\n{}", t("importSafe"));
            let (th, keys) = (app.th, p.secrets);
            let mut go = false;
            let end = modal(app, ctx, t("backupLoad"), 460.0, |ui| {
                body(ui, |ui| {
                    widgets::hint(ui, &th, &explain);
                    if keys {
                        widgets::hint(ui, &th, t("importKeys"));
                        widgets::password(ui, password, t("backupPasswordOld"));
                    }
                });
                foot(ui, |ui| go = button(ui, &th, "", t("restore"), Look::Main).clicked());
            });
            if go {
                let ask = Ask::ImportBackup { text: text.clone(), password: password.clone() };
                // With a wrong password the dialog stays, nothing was changed.
                app.ask(ask, |app, _: serde_json::Value| {
                    app.close();
                    app.reload();
                    app.notify(t("imported").into(), Tone::Good, None);
                });
            } else if end {
                app.close();
            }
        }
        Dialog::Feeds(s) => cloud::feeds(app, ctx, s),
        Dialog::Remove { ids, files } => remove(app, ctx, ids, files),
        Dialog::Address { id, text } => {
            let id = *id;
            if ask_text(app, ctx, t("changeUrl"), t("address"), text, t("resume"), 3) {
                app.ask(Ask::SetUrl { id, url: text.clone() }, move |app, _: serde_json::Value| {
                    app.run(Ask::Resume { ids: vec![id] })
                });
                app.close();
            }
        }
        Dialog::Password { id, user, password } => {
            let id = *id;
            let web = app.items.get(&id).is_some_and(|i| i.kind == Kind::Http);
            let th = app.th;
            let mut go = false;
            let end = modal(app, ctx, t("password"), 430.0, |ui| {
                body(ui, |ui| {
                    widgets::hint(ui, &th, t("passwordBody"));
                    if web {
                        widgets::input(ui, user, t("username"));
                    }
                    let r = widgets::password(ui, password, t("password"));
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                foot(ui, |ui| go |= button(ui, &th, "", t("resume"), Look::Main).clicked());
            });
            if go {
                let ask = Ask::SetLogin { id, username: user.clone(), password: std::mem::take(password) };
                app.ask(ask, move |app, _: serde_json::Value| app.run(Ask::Resume { ids: vec![id] }));
            }
            if go || end {
                app.close();
            }
        }
        Dialog::Risk { id, risk } => {
            let (id, risk) = (*id, *risk);
            let name = app.items.get(&id).map_or(String::new(), |i| i.file_name.clone());
            let (title, text) = match risk {
                Risk::Program => (t("riskProgram"), tf("riskProgramBody", &[&name])),
                Risk::Disguised => (t("riskDisguised"), tf("riskDisguisedBody", &[&name])),
                Risk::Flagged => (t("riskFlagged"), tf("riskFlaggedBody", &[&name])),
            };
            if confirm(app, ctx, title, &text, t("openAnyway")) {
                app.run(Ask::OpenFile { id, confirmed: true });
            }
        }
        Dialog::CloudDelete { account, id, name } => {
            let ask = Ask::DeleteFromLibrary { account: account.clone(), id: id.clone() };
            if confirm(app, ctx, &tf("removeTitle", &[name]), t("cloudDeleteBody"), t("cloudDelete")) {
                app.ask(ask, |app, _: serde_json::Value| cloud::load(app));
            }
        }
        Dialog::Tool { id, resume } => {
            let (tool, resume) = (id.clone(), *resume);
            if app.installed(&tool) {
                app.run(Ask::Resume { ids: vec![resume] });
                return app.close();
            }
            let (th, view) = (app.th, settings::ToolView::new(app, &tool));
            let mut act = None;
            let end = modal(app, ctx, t("componentTitle"), 520.0, |ui| {
                body(ui, |ui| {
                    ui.label(t("componentBody"));
                    act = view.show(ui, &th, "");
                });
            });
            settings::tool_act(app, act);
            if end {
                app.close();
            }
        }
        Dialog::Queue { queue, new } => edit_queue(app, ctx, queue, *new),
        Dialog::Countdown { queue, action, end } => {
            let left = end.saturating_duration_since(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(250));
            let what = match action {
                FinishAction::Exit => t("actExit"),
                FinishAction::Sleep => t("actSleep"),
                FinishAction::Shutdown => t("actShutdown"),
                FinishAction::None => t("actNone"),
            };
            let (action, name) = (*action, app.queue_name(queue));
            let text = tf("countdownBody", &[what, &left.as_secs().to_string()]);
            if confirm(app, ctx, &tf("countdown", &[&name]), &text, t("now")) || left.is_zero() && !app.motion.leaving {
                app.run(Ask::FinishAction { action });
                app.close();
            }
        }
        Dialog::Rename { account, id, name, tags } => {
            let th = app.th;
            let mut go = false;
            let end = modal(app, ctx, t("rename"), 470.0, |ui| {
                body(ui, |ui| {
                    widgets::field(ui, &th, t("name"), |ui| widgets::input(ui, name, ""));
                    widgets::field(ui, &th, t("tags"), |ui| widgets::input(ui, tags, t("tagsHint")));
                });
                foot(ui, |ui| go = button(ui, &th, "", t("save"), Look::Main).clicked());
            });
            if go && !name.trim().is_empty() {
                let list = tags.split(',').map(str::trim).filter(|x| !x.is_empty()).map(Into::into).collect();
                let ask = Ask::EditLibrary {
                    account: account.clone(),
                    id: id.clone(),
                    name: Some(name.trim().into()),
                    tags: Some(list),
                    airlocked: None,
                };
                app.ask(ask, |app, _: serde_json::Value| cloud::load(app));
            }
            if go || end {
                app.close();
            }
        }
        Dialog::Trackers { id, text, problem } => trackers(app, ctx, *id, text, problem),
    }
}

// ---- frame ------------------------------------------------------------------------

/// What the frame needs to know about the app, so that the contents may change
/// everything else meanwhile.
pub struct Place {
    th: crate::theme::Theme,
    from: egui::Pos2,
    at: f32,
}

impl Place {
    pub fn of(app: &App, ctx: &egui::Context, at: f32) -> Self {
        Self { th: app.th, from: island::origin(app, ctx), at }
    }
}

/// Shows a dialog. Returns whether the user wants to leave it.
pub fn modal(app: &App, ctx: &egui::Context, title: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    layer(&Place::of(app, ctx, app.motion.at), ctx, "dialog", title, width, add)
}

pub fn layer(place: &Place, ctx: &egui::Context, name: &str, title: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let Place { th, from, at } = *place;
    let screen = ctx.content_rect();
    let mut close = false;
    let shade = egui::Area::new(Id::unique((name, "shade"))).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha((130.0 * at.clamp(0.0, 1.0)) as u8));
    });
    let width = width.min(screen.width() - 40.0);
    let center = pos2(screen.center().x.round(), ((screen.top() + 52.0 + screen.bottom()) / 2.0).round());
    let area = egui::Area::new(Id::unique(name))
        .order(Order::Middle)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(center)
        .constrain(false);
    let out = area.show(ctx, |ui| {
        // The place depends on the height, which must not depend on the place.
        ui.set_max_height(screen.height());
        ui.set_opacity((at * 3.0).clamp(0.0, 1.0));
        let shadow = egui::epaint::Shadow {
            offset: [0, 14],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if th.dark { 130 } else { 60 }),
        };
        Frame::new().fill(th.panel).stroke(Stroke::new(1.0, th.line)).corner_radius(14).shadow(shadow).show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new().inner_margin(Margin { left: 20, right: 12, top: 12, bottom: 6 }).show(ui, |ui| {
                widgets::row(
                    ui,
                    |ui| {
                        let w = ui.available_width();
                        widgets::line(ui, title, bold(20.0), th.text, w);
                    },
                    |ui| close = icon_button(ui, &th, "x", t("close")).clicked(),
                );
            });
            add(ui);
        });
    });
    // A click brings an area to the front, but the shade belongs below.
    ctx.move_to_top(shade.response.layer_id);
    ctx.move_to_top(out.response.layer_id);
    // Seen from the island it is small and far up.
    let s = 0.35 + 0.65 * at;
    let c = out.response.rect.center();
    let to = from + (c - from) * at;
    let transform = if at == 1.0 { TSTransform::IDENTITY } else { TSTransform::new(to.to_vec2() - c.to_vec2() * s, s) };
    ctx.set_transform_layer(out.response.layer_id, transform);
    let popup = egui::Popup::is_any_open(ctx);
    close || !popup && ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

/// The part that scrolls.
pub fn body(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    body_with(ui, 60.0, add);
}

pub fn body_with(ui: &mut Ui, below: f32, add: impl FnOnce(&mut Ui)) {
    let room = ui.ctx().content_rect().height() - 52.0 - 28.0 - 54.0 - below;
    egui::ScrollArea::vertical().max_height(room.max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { left: 20, right: 20, top: 8, bottom: 18 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
            add(ui);
        });
    });
}

/// Buttons at the bottom, the most important one first and at the right.
pub fn foot(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let line = ui.visuals().window_stroke;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.top(), line);
    let inner = r.shrink2(vec2(20.0, 12.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui);
    });
}

/// Asks before something that cannot be taken back. Closes by itself.
fn confirm(app: &mut App, ctx: &egui::Context, title: &str, text: &str, yes: &str) -> bool {
    let th = app.th;
    let (mut go, mut no) = (false, false);
    let end = modal(app, ctx, title, 450.0, |ui| {
        body(ui, |ui| {
            ui.label(text);
        });
        foot(ui, |ui| {
            no = button(ui, &th, "", t("cancel"), Look::Main).clicked();
            go = button(ui, &th, "", yes, Look::Danger).clicked();
        });
    });
    if go || no || end {
        app.close();
    }
    go
}

fn ask_text(app: &mut App, ctx: &egui::Context, title: &str, label: &str, text: &mut String, yes: &str, rows: usize) -> bool {
    let th = app.th;
    let mut go = false;
    let end = modal(app, ctx, title, 540.0, |ui| {
        body(ui, |ui| {
            widgets::field(ui, &th, label, |ui| widgets::lines(ui, text, rows, ""));
        });
        foot(ui, |ui| go = button(ui, &th, "", yes, Look::Main).clicked());
    });
    if end {
        app.close();
    }
    go && !text.trim().is_empty()
}

// ---- small dialogs ------------------------------------------------------------------

fn remove(app: &mut App, ctx: &egui::Context, ids: &[downdraft_engine::Id], files: &mut bool) {
    let th = app.th;
    let rows: Vec<&Item> = ids.iter().filter_map(|id| app.items.get(id)).collect();
    if rows.is_empty() {
        return app.close();
    }
    let what = if rows.len() == 1 { rows[0].file_name.clone() } else { tf("removeMany", &[&rows.len().to_string()]) };
    let (open, done) = (rows.iter().any(|r| r.status != Status::Completed), rows.iter().any(|r| r.status == Status::Completed));
    let (mut go, mut no) = (false, false);
    let end = modal(app, ctx, &tf("removeTitle", &[&what]), 450.0, |ui| {
        body(ui, |ui| {
            if open {
                ui.label(t("removeBody"));
            }
            if done {
                widgets::toggle(ui, &th, files, t("deleteFiles"), "");
            }
        });
        foot(ui, |ui| {
            go = button(ui, &th, "", t("remove"), Look::Main).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
            no = button(ui, &th, "", t("cancel"), Look::Plain).clicked();
        });
    });
    if go {
        app.run(Ask::Remove { ids: ids.to_vec(), files: *files });
    }
    if go || no || end {
        app.close();
    }
}

fn edit_queue(app: &mut App, ctx: &egui::Context, q: &mut Queue, new: bool) {
    let th = app.th;
    let main = q.id == MAIN_QUEUE;
    let (mut go, mut gone) = (false, false);
    let end = modal(app, ctx, t(if new { "newQueue" } else { "editQueue" }), 520.0, |ui| {
        body(ui, |ui| {
            if !main {
                widgets::field(ui, &th, t("name"), |ui| widgets::input(ui, &mut q.name, ""));
            }
            widgets::halves(
                ui,
                |ui| {
                    widgets::field(ui, &th, t("parallel"), |ui| {
                        if let Some(n) = widgets::number(ui, "parallel", q.max_active as u64, 1..=32) {
                            q.max_active = n as usize;
                        }
                    });
                },
                |ui| {
                    widgets::field(ui, &th, t("whenDone"), |ui| {
                        let options = [
                            (FinishAction::None, t("actNone")),
                            (FinishAction::Exit, t("actExit")),
                            (FinishAction::Sleep, t("actSleep")),
                            (FinishAction::Shutdown, t("actShutdown")),
                        ];
                        widgets::select(ui, "when-done", &mut q.on_finish, &options.map(|o| (o.0, o.1.into())));
                    });
                },
            );
            widgets::field(ui, &th, t("queueLimit"), |ui| {
                if let Some(n) = widgets::number(ui, "queue-limit", q.speed_limit / 1024, 0..=10_000_000) {
                    q.speed_limit = n * 1024;
                }
            });
            widgets::toggle(ui, &th, &mut q.schedule.enabled, t("schedule"), "");
            if q.schedule.enabled {
                let mut stop = q.schedule.stop.clone().unwrap_or_default();
                widgets::halves(
                    ui,
                    |ui| {
                        widgets::field(ui, &th, t("from"), |ui| widgets::input(ui, &mut q.schedule.start, "01:00"));
                    },
                    |ui| {
                        widgets::field(ui, &th, t("until"), |ui| widgets::input(ui, &mut stop, "07:00"));
                    },
                );
                q.schedule.stop = Some(stop).filter(|s| !s.trim().is_empty());
                widgets::field(ui, &th, t("days"), |ui| {
                    ui.horizontal(|ui| {
                        for (n, on) in q.schedule.days.iter_mut().enumerate() {
                            let (r, b) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
                            if b.clicked() {
                                *on = !*on;
                            }
                            let name = t("weekdays").split(' ').nth(n).unwrap_or("");
                            b.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
                            ui.painter().rect_filled(r, 8.0, if *on { th.accent } else { th.track });
                            widgets::centered(ui, r, name, bold(13.5), if *on { th.on_accent } else { th.dim });
                        }
                    });
                });
            }
        });
        foot(ui, |ui| {
            let ok = main || !q.name.trim().is_empty();
            go = ui.add_enabled_ui(ok, |ui| button(ui, &th, "", t("save"), Look::Main)).inner.clicked();
            if !main && !new {
                gone = button(ui, &th, "trash-2", t("deleteQueue"), Look::Danger).clicked();
            }
        });
    });
    if go {
        if new {
            q.id = format!("q{}", random_hex(4));
        }
        app.run(Ask::SaveQueue { queue: q.clone() });
    }
    if gone {
        app.run(Ask::RemoveQueue { id: q.id.clone() });
    }
    if go || gone || end {
        app.close();
    }
}

pub fn open_trackers(app: &mut App, id: downdraft_engine::Id) {
    app.ask(Ask::Trackers { id: Some(id) }, move |app, list: Vec<String>| {
        app.open(Dialog::Trackers { id, text: list.join("\n"), problem: String::new() });
    });
}

fn trackers(app: &mut App, ctx: &egui::Context, id: downdraft_engine::Id, text: &mut String, problem: &str) {
    let th = app.th;
    let private = app.items.get(&id).is_some_and(|i| i.info.private);
    let mut go = false;
    let end = modal(app, ctx, t("trackersOwn"), 580.0, |ui| {
        body(ui, |ui| {
            if private {
                widgets::colored(ui, t("privateTorrent"), th.bad);
            }
            widgets::hint(ui, &th, t("trackersOwnHint"));
            widgets::lines(ui, text, 7, "udp://tracker.example.org:1337/announce");
            if !problem.is_empty() {
                widgets::colored(ui, problem, th.bad);
            }
        });
        foot(ui, |ui| go = button(ui, &th, "", t("save"), Look::Main).clicked());
    });
    if go {
        let list = text.lines().map(Into::into).collect();
        app.ask_or(Ask::SetTrackers { id: Some(id), list }, |app, r: Result<Vec<String>, Failure>| match r {
            Ok(list) => {
                app.notify(tf("trackersSaved", &[&list.len().to_string()]), crate::app::Tone::Good, None);
                app.close();
            }
            Err(e) => {
                if let Some(Dialog::Trackers { problem, .. }) = &mut app.dialog {
                    *problem = failure(&e.code, &e.message);
                }
            }
        });
    }
    if end {
        app.close();
    }
}

/// Shown once before the first torrent, Usenet download or search.
fn consent(app: &mut App, ctx: &egui::Context) {
    let th = app.th;
    let Some((then, mut agreed)) = app.asking.take() else { return };
    let (mut go, mut no) = (false, false);
    let end = layer(&Place::of(app, ctx, 1.0), ctx, "consent", t("consentTitle"), 580.0, |ui| {
        body(ui, |ui| {
            ui.label(t("consent1"));
            ui.label(egui::RichText::new(t("consent2")).font(bold(14.5)));
            ui.label(t("consent3"));
            ui.label(t("consent4"));
            let fill = mix(th.panel, th.raised, 0.45);
            Frame::new().fill(fill).stroke(Stroke::new(1.0, th.line)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                widgets::toggle(ui, &th, &mut agreed, t("consentAgree"), "");
            });
        });
        foot(ui, |ui| {
            go = ui.add_enabled_ui(agreed, |ui| button(ui, &th, "", t("consentAccept"), Look::Main)).inner.clicked();
            no = button(ui, &th, "", t("cancel"), Look::Plain).clicked();
        });
    });
    if go {
        app.ask(Ask::AcceptTerms, |app, _: serde_json::Value| {
            app.settings.consent.version = CONSENT_VERSION;
            app.agreed(then);
        });
    } else if !no && !end {
        app.asking = Some((then, agreed));
    }
}
