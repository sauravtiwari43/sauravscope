//! Replays a script against the real app and saves what it draws.
//!
//! `TOUR` names the script, one step per line; `TOUR_OUT` is the folder for
//! pictures (PPM) and frame times. Real mouse and keyboard input is ignored.

use eframe::egui::{
    Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, RawInput, ScreenshotCallback,
    TouchPhase, Ui, ViewportCommand, pos2, vec2,
};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub struct Tour {
    app: Box<dyn eframe::App>,
    steps: VecDeque<String>,
    until: Instant,
    pending: Vec<Event>,
    at: eframe::egui::Pos2,
    shooting: Arc<AtomicBool>,
    out: String,
    last: Option<Instant>,
    frames: Vec<(f32, f32)>,
}

/// Out of the way of whoever is using the computer.
pub fn off_screen(mut options: eframe::NativeOptions) -> eframe::NativeOptions {
    // macOS does not draw windows that nobody could see.
    let at = if cfg!(target_os = "macos") { [40.0, 40.0] } else { [-6000.0, 100.0] };
    options.viewport = options.viewport.with_position(at).with_active(false).with_taskbar(false);
    options
}

impl Tour {
    pub fn new(app: Box<dyn eframe::App>) -> Tour {
        let script = std::fs::read_to_string(std::env::var("TOUR").expect("TOUR")).expect("script");
        Tour {
            app,
            steps: script.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect(),
            until: Instant::now(),
            pending: vec![],
            at: pos2(0.0, 0.0),
            shooting: Arc::default(),
            out: std::env::var("TOUR_OUT").expect("TOUR_OUT"),
            last: None,
            frames: vec![],
        }
    }

    fn button(&mut self, button: PointerButton, times: usize) {
        self.pending.push(Event::PointerMoved(self.at));
        for _ in 0..times {
            for pressed in [true, false] {
                self.pending.push(Event::PointerButton { pos: self.at, button, pressed, modifiers: Modifiers::NONE });
            }
        }
    }

    fn step(&mut self, ctx: &Context) {
        if Instant::now() < self.until || !self.pending.is_empty() || self.shooting.load(Relaxed) {
            return;
        }
        let Some(line) = self.steps.pop_front() else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        let (verb, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let nums: Vec<f32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
        if let ("move" | "click" | "double" | "right", [x, y]) = (verb, &nums[..]) {
            self.at = pos2(*x, *y);
        }
        match verb {
            "wait" => self.until = Instant::now() + Duration::from_secs_f32(nums[0]),
            "move" => self.pending.push(Event::PointerMoved(self.at)),
            "click" => self.button(PointerButton::Primary, 1),
            "double" => self.button(PointerButton::Primary, 2),
            "right" => self.button(PointerButton::Secondary, 1),
            "text" => self.pending.push(Event::Text(rest.to_owned())),
            "scroll" => self.pending.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, nums[0]),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: MouseWheelSource::Wheel,
            }),
            "key" => {
                let mut modifiers = Modifiers::NONE;
                let mut key = None;
                for part in rest.split('+') {
                    match part {
                        "Ctrl" => modifiers = modifiers | Modifiers::CTRL | Modifiers::COMMAND,
                        "Cmd" => modifiers = modifiers | Modifiers::MAC_CMD | Modifiers::COMMAND,
                        "Alt" => modifiers |= Modifiers::ALT,
                        "Shift" => modifiers |= Modifiers::SHIFT,
                        k => key = Key::from_name(k),
                    }
                }
                let key = key.expect("key name");
                for pressed in [true, false] {
                    self.pending.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
                }
            }
            "shot" => {
                let (path, busy) = (format!("{}/{rest}.ppm", self.out), self.shooting.clone());
                busy.store(true, Relaxed);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |image| {
                    let mut data =
                        format!("P6\n{} {}\n255\n", image.resolution()[0], image.resolution()[1]).into_bytes();
                    data.extend(image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]));
                    std::fs::write(path, data).unwrap();
                    busy.store(false, Relaxed);
                })));
            }
            "frames" => {
                let mut gaps: Vec<f32> = self.frames.iter().map(|f| f.0).collect();
                let mut work: Vec<f32> = self.frames.iter().map(|f| f.1).collect();
                gaps.sort_by(f32::total_cmp);
                work.sort_by(f32::total_cmp);
                let at = |v: &[f32], q: f32| v.get(((v.len() - 1) as f32 * q) as usize).copied().unwrap_or(0.0);
                if !gaps.is_empty() {
                    self.log(&format!(
                        "{rest}: {} frames, gap median {:.1} p95 {:.1} max {:.1} ms, work median {:.1} p95 {:.1} max {:.1} ms",
                        gaps.len(),
                        at(&gaps, 0.5),
                        at(&gaps, 0.95),
                        at(&gaps, 1.0),
                        at(&work, 0.5),
                        at(&work, 0.95),
                        at(&work, 1.0)
                    ));
                }
                self.frames.clear();
            }
            other => panic!("unknown step {other}"),
        }
    }

    fn log(&self, line: &str) {
        let mut f =
            std::fs::OpenOptions::new().create(true).append(true).open(format!("{}/log.txt", self.out)).unwrap();
        writeln!(f, "{line}").unwrap();
    }
}

impl eframe::App for Tour {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
        raw.events.clear();
        raw.focused = true;
        self.step(ctx);
        raw.events.append(&mut self.pending);
        ctx.request_repaint();
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let begin = Instant::now();
        let gap = self.last.replace(begin).map(|l| (begin - l).as_secs_f32() * 1000.0);
        self.app.ui(ui, frame);
        if let Some(g) = gap {
            self.frames.push((g, begin.elapsed().as_secs_f32() * 1000.0));
        }
    }
}
