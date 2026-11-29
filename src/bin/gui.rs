#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use twoscribe::{engine, models, to_srt, to_text, Turn};

enum Msg {
    Progress(String, f32),
    ModelsReady,
    Result(Vec<Turn>),
    Error(String),
}

struct App {
    rx: Option<Receiver<Msg>>,
    status: String,
    frac: f32,
    busy: bool,
    turns: Vec<Turn>,
    error: String,
    file: Option<PathBuf>,
    speakers: i32, // 0 = auto-detect
}

impl App {
    fn new() -> Self {
        let mut a = App { rx: None, status: String::new(), frac: 0.0, busy: false, turns: vec![], error: String::new(), file: None, speakers: 0 };
        if !models::ready() {
            a.start_download();
        }
        a
    }

    fn start_download(&mut self) {
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.busy = true;
        self.error.clear();
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let r = models::download(&move |l, f| {
                let _ = t2.send(Msg::Progress(l.to_string(), f));
            });
            let _ = tx.send(match r {
                Ok(()) => Msg::ModelsReady,
                Err(e) => Msg::Error(format!("{e}")),
            });
        });
    }

    fn start_transcribe(&mut self, path: PathBuf) {
        if self.busy {
            return;
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.busy = true;
        self.turns.clear();
        self.error.clear();
        self.file = Some(path.clone());
        let speakers = self.speakers;
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let r = engine::run(&path, speakers, engine::default_threads(), &move |l, f| {
                let _ = t2.send(Msg::Progress(l.to_string(), f));
            });
            let _ = tx.send(match r {
                Ok(t) => Msg::Result(t),
                Err(e) => Msg::Error(format!("{e}")),
            });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if let Some(rx) = &self.rx {
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Progress(l, f) => {
                        self.status = l;
                        self.frac = f;
                    }
                    Msg::ModelsReady => {
                        self.busy = false;
                        self.status = "Ready".into();
                    }
                    Msg::Result(t) => {
                        self.busy = false;
                        let n = t.iter().map(|x| x.speaker).max().unwrap_or(0);
                        self.turns = t;
                        self.status = format!("Done, {n} speaker(s) found");
                    }
                    Msg::Error(e) => {
                        self.busy = false;
                        self.error = e;
                    }
                }
            }
        }
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(p) = dropped {
            if models::ready() {
                self.start_transcribe(p);
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("TwoScribe");
            ui.label("Offline transcription with automatic speaker detection. Nothing leaves this PC.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can = !self.busy && models::ready();
                if ui.add_enabled(can, egui::Button::new("Choose audio or video file...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        self.start_transcribe(p);
                    }
                }
                ui.label("or drop a file on this window");
                ui.add_enabled_ui(!self.busy, |ui| {
                    egui::ComboBox::from_label("Speakers")
                        .selected_text(if self.speakers == 0 { "Auto".to_string() } else { self.speakers.to_string() })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.speakers, 0, "Auto");
                            for n in 1..=8 {
                                ui.selectable_value(&mut self.speakers, n, n.to_string());
                            }
                        });
                });
                if !self.error.is_empty() && !models::ready() && !self.busy && ui.button("Retry download").clicked() {
                    self.start_download();
                }
            });
            if let Some(f) = &self.file {
                ui.label(format!("File: {}", f.display()));
            }
            if self.busy {
                ui.add(egui::ProgressBar::new(self.frac).text(self.status.clone()).animate(true));
            } else if !self.status.is_empty() && self.error.is_empty() {
                ui.label(&self.status);
            }
            if !self.error.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(220, 70, 70), format!("Error: {}", self.error));
            }
            if !self.turns.is_empty() {
                ui.horizontal(|ui| {
                    if ui.button("Copy").clicked() {
                        ctx.copy_text(to_text(&self.turns));
                    }
                    if ui.button("Save .txt").clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_file_name("transcript.txt").save_file() {
                            let _ = std::fs::write(p, to_text(&self.turns));
                        }
                    }
                    if ui.button("Save .srt").clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_file_name("transcript.srt").save_file() {
                            let _ = std::fs::write(p, to_srt(&self.turns));
                        }
                    }
                });
            }
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for t in &self.turns {
                    let pal = [(90, 160, 255), (255, 170, 70), (120, 200, 120), (220, 120, 200), (200, 200, 90), (120, 200, 210), (230, 110, 110), (170, 150, 230)];
                    let (r, gg, b) = pal[(t.speaker.max(1) - 1) % pal.len()];
                    let col = egui::Color32::from_rgb(r, gg, b);
                    let s = t.start as u64;
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(col, format!("[{:02}:{:02}] Speaker {}:", s / 60, s % 60, t.speaker));
                        ui.label(&t.text);
                    });
                    ui.add_space(4.0);
                }
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([860.0, 640.0]).with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("TwoScribe", opts, Box::new(|_cc| Ok(Box::new(App::new()))))
}
