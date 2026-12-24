//! Preferences, kept as `key=value` lines in `settings.txt`.

use crate::theme::{Choice, Face, Skin, TINTS};
use eframe::egui::ThemePreference;
use sauravscope::layout::{DETAIL, DETAILS};
use sauravscope::paint::By;
use sauravscope::tree::Metric;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Motion {
    /// Follow the system animation setting.
    #[default]
    System,
    Full,
    Reduced,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub theme: ThemePreference,
    pub skin: Skin,
    /// Index into `TINTS`.
    pub tint: usize,
    /// How much shows through glass, in percent.
    pub clear: u8,
    pub distinct: bool,
    pub by: By,
    pub detail: usize,
    pub font: Face,
    pub pictures: bool,
    pub motion: Motion,
    pub metric: Metric,
    pub sidebar: bool,
    /// Keep sizes from each scan, to compare later ones with.
    pub history: bool,
    /// Answer the search shortcut in any app.
    pub anywhere: bool,
    /// Like `Alt+Shift+F`.
    pub shortcut: String,
    /// Warn when a drive is nearly full.
    pub watch: bool,
    pub recent: Vec<String>,
}

#[cfg(windows)]
pub const SHORTCUT: &str = "Alt+Shift+F";
#[cfg(target_os = "macos")]
pub const SHORTCUT: &str = "Ctrl+Alt+F";

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            skin: Skin::Classic,
            tint: 0,
            clear: 50,
            distinct: false,
            by: By::Type,
            detail: DETAIL,
            font: Face::System,
            pictures: false,
            motion: Motion::System,
            metric: Metric::OnDisk,
            sidebar: true,
            history: true,
            anywhere: false,
            shortcut: SHORTCUT.into(),
            watch: false,
            recent: Vec::new(),
        }
    }
}

const MAX_RECENT: usize = 6;

const THEMES: [(&str, ThemePreference); 3] =
    [("system", ThemePreference::System), ("light", ThemePreference::Light), ("dark", ThemePreference::Dark)];
const MOTIONS: [(&str, Motion); 3] = [("system", Motion::System), ("full", Motion::Full), ("reduced", Motion::Reduced)];
const METRICS: [(&str, Metric); 2] = [("disk", Metric::OnDisk), ("logical", Metric::Logical)];
const BYS: [(&str, By); 3] = [("type", By::Type), ("folder", By::Folder), ("age", By::Age)];
const SWITCH: [(&str, bool); 2] = [("on", true), ("off", false)];

fn read<T: Copy>(table: &[(&str, T)], word: &str, into: &mut T) {
    if let Some(x) = table.iter().find(|x| x.0 == word) {
        *into = x.1;
    }
}
fn word<T: PartialEq>(table: &[(&'static str, T)], value: &T) -> &'static str {
    table.iter().find(|x| x.1 == *value).map_or("", |x| x.0)
}

fn file() -> Option<PathBuf> {
    Some(sauravscope::os::settings_dir()?.join("settings.txt"))
}

impl Settings {
    pub fn load() -> Settings {
        Settings::parse(&file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default())
    }

    /// When the file last changed, for noticing changes made by another window.
    pub fn changed() -> Option<SystemTime> {
        std::fs::metadata(file()?).ok()?.modified().ok()
    }

    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "theme" => read(&THEMES, value, &mut s.theme),
                "skin" => s.skin = Skin::ALL.into_iter().find(|k| k.key() == value).unwrap_or_default(),
                "tint" => s.tint = TINTS.iter().position(|t| t.0 == value).unwrap_or(0),
                "clear" => s.clear = value.parse().unwrap_or(s.clear).min(100),
                "distinct" => read(&SWITCH, value, &mut s.distinct),
                "by" => read(&BYS, value, &mut s.by),
                "detail" => s.detail = value.parse().unwrap_or(DETAIL).min(DETAILS - 1),
                "font" => s.font = Face::ALL.into_iter().find(|f| f.label() == value).unwrap_or_default(),
                "pictures" => read(&SWITCH, value, &mut s.pictures),
                "motion" => read(&MOTIONS, value, &mut s.motion),
                "metric" => read(&METRICS, value, &mut s.metric),
                "sidebar" => read(&SWITCH, value, &mut s.sidebar),
                "history" => read(&SWITCH, value, &mut s.history),
                "anywhere" => read(&SWITCH, value, &mut s.anywhere),
                "shortcut" if sauravscope::shortcut::Shortcut::parse(value).is_some() => s.shortcut = value.to_owned(),
                "watch" => read(&SWITCH, value, &mut s.watch),
                "recent" if s.recent.len() < MAX_RECENT => s.recent.push(value.to_owned()),
                _ => {}
            }
        }
        s
    }

    fn text(&self) -> String {
        let switch = |b: bool| word(&SWITCH, &b);
        let mut text = String::new();
        for (key, value) in [
            ("theme", word(&THEMES, &self.theme)),
            ("skin", self.skin.key()),
            ("tint", TINTS[self.tint.min(TINTS.len() - 1)].0),
            ("clear", &self.clear.to_string()),
            ("distinct", switch(self.distinct)),
            ("by", word(&BYS, &self.by)),
            ("detail", &self.detail.to_string()),
            ("font", self.font.label()),
            ("pictures", switch(self.pictures)),
            ("motion", word(&MOTIONS, &self.motion)),
            ("metric", word(&METRICS, &self.metric)),
            ("sidebar", switch(self.sidebar)),
            ("history", switch(self.history)),
            ("anywhere", switch(self.anywhere)),
            ("shortcut", &self.shortcut),
            ("watch", switch(self.watch)),
        ]
        .into_iter()
        .chain(self.recent.iter().map(|r| ("recent", r.as_str())))
        {
            text += &format!("{key}={value}\n");
        }
        text
    }

    /// Losing a preference is not worth interrupting anyone, so errors are ignored.
    pub fn save(&self) {
        if let Some(f) = file() {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, self.text());
        }
    }

    pub fn remember(&mut self, path: &str) {
        self.recent.retain(|r| !r.eq_ignore_ascii_case(path));
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
        self.save();
    }

    pub fn choice(&self, behind: bool) -> Choice {
        Choice { skin: self.skin, tint: self.tint, clear: self.clear as f32 / 100.0, distinct: self.distinct, behind }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_survives_a_restart() {
        let s = Settings {
            theme: ThemePreference::Dark,
            skin: Skin::Pastel,
            tint: 3,
            clear: 80,
            distinct: true,
            by: By::Age,
            detail: 1,
            font: Face::OpenSans,
            pictures: true,
            motion: Motion::Reduced,
            metric: Metric::Logical,
            sidebar: false,
            history: false,
            anywhere: true,
            shortcut: "Ctrl+Alt+K".into(),
            watch: true,
            recent: vec![r"D:\a=b".into(), "C:\\".into()],
        };
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
    }

    #[test]
    fn nonsense_falls_back() {
        assert_eq!(
            Settings::parse("skin=Plaid\nclear=lots\ndetail=99\nshortcut=F\nfont=\ntheme=x"),
            Settings { detail: DETAILS - 1, ..Settings::default() }
        );
    }
}
