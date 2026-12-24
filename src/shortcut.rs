//! A key combination that works in any app, like `Alt+Shift+F`.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    /// An upper-case letter, a digit, a space, or F1 to F12 as 1 to 12.
    pub key: Key,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    F(u8),
}

impl Default for Key {
    fn default() -> Self {
        Key::Char(' ')
    }
}

impl Shortcut {
    /// Reads a combination. It needs a key and one of Ctrl, Alt or Cmd, so that
    /// ordinary typing never sets it off.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut s = Shortcut::default();
        let mut key = None;
        for part in text.split('+') {
            match part.trim() {
                "Ctrl" => s.ctrl = true,
                "Alt" => s.alt = true,
                "Shift" => s.shift = true,
                "Cmd" => s.cmd = true,
                k if key.is_none() => key = Some(parse_key(k)?),
                _ => return None,
            }
        }
        s.key = key?;
        (s.ctrl || s.alt || s.cmd).then_some(s)
    }
}

fn parse_key(k: &str) -> Option<Key> {
    if k == "Space" {
        return Some(Key::Char(' '));
    }
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse().ok()) {
        return (1..=12).contains(&n).then_some(Key::F(n));
    }
    let mut c = k.chars();
    match (c.next(), c.next()) {
        (Some(x), None) if x.is_ascii_uppercase() || x.is_ascii_digit() => Some(Key::Char(x)),
        _ => None,
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.cmd, "Cmd+")] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.key {
            Key::Char(' ') => f.write_str("Space"),
            Key::Char(c) => write!(f, "{c}"),
            Key::F(n) => write!(f, "F{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes() {
        for t in ["Alt+Shift+F", "Ctrl+Space", "Ctrl+Alt+Shift+Cmd+9", "Alt+F12", "Cmd+K"] {
            assert_eq!(Shortcut::parse(t).unwrap().to_string(), t);
        }
        for t in ["", "F", "Shift+F", "Ctrl", "Ctrl+", "Ctrl+A+B", "Ctrl+F13", "Ctrl+é", "Ctrl+f"] {
            assert_eq!(Shortcut::parse(t), None, "{t}");
        }
    }
}
