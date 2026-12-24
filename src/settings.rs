//! Preferences, kept as `key=value` lines in `settings.txt`.

use eframe::egui::ThemePreference;
use sauravscope::tree::Metric;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Motion {
    /// Follow the system animation setting.
    #[default]
    System,
    Full,
    Reduced,
}

pub struct Settings {
    pub theme: ThemePreference,
    pub motion: Motion,
    pub metric: Metric,
    pub sidebar: bool,
    /// Keep sizes from each scan, to compare later ones with.
    pub history: bool,
    pub recent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            motion: Motion::System,
            metric: Metric::OnDisk,
            sidebar: true,
            history: true,
            recent: Vec::new(),
        }
    }
}

const MAX_RECENT: usize = 6;

fn file() -> Option<PathBuf> {
    Some(sauravscope::os::settings_dir()?.join("settings.txt"))
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match (key, value) {
                ("theme", "dark") => s.theme = ThemePreference::Dark,
                ("theme", "light") => s.theme = ThemePreference::Light,
                ("motion", "full") => s.motion = Motion::Full,
                ("motion", "reduced") => s.motion = Motion::Reduced,
                ("metric", "logical") => s.metric = Metric::Logical,
                ("sidebar", "off") => s.sidebar = false,
                ("history", "off") => s.history = false,
                ("recent", path) if s.recent.len() < MAX_RECENT => s.recent.push(path.to_owned()),
                _ => {}
            }
        }
        s
    }

    /// Losing a preference is not worth interrupting anyone, so errors are ignored.
    pub fn save(&self) {
        let theme = match self.theme {
            ThemePreference::Dark => "dark",
            ThemePreference::Light => "light",
            ThemePreference::System => "system",
        };
        let motion = match self.motion {
            Motion::System => "system",
            Motion::Full => "full",
            Motion::Reduced => "reduced",
        };
        let metric = if self.metric == Metric::Logical { "logical" } else { "disk" };
        let sidebar = if self.sidebar { "on" } else { "off" };
        let history = if self.history { "on" } else { "off" };
        let mut text =
            format!("theme={theme}\nmotion={motion}\nmetric={metric}\nsidebar={sidebar}\nhistory={history}\n");
        for r in &self.recent {
            text.push_str(&format!("recent={r}\n"));
        }
        if let Some(f) = file() {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, text);
        }
    }

    pub fn remember(&mut self, path: &str) {
        self.recent.retain(|r| !r.eq_ignore_ascii_case(path));
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
        self.save();
    }
}
