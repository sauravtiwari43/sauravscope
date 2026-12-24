//! The search box language, e.g. `holiday *.mp4 >100mb older:1y -backup`.
//!
//! Every condition must hold, except that extensions and types widen each other
//! (`*.mp4 type:audio` means either). Words also match on folder names, in which
//! case everything inside the folder matches.

use crate::category::Category;
use crate::tree::{Node, flag};

#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    pattern: String,
    glob: bool,
    pub exclude: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub terms: Vec<Term>,
    exts: Vec<String>,
    not_exts: Vec<String>,
    cats: u16,
    min: Option<u64>,
    max: Option<u64>,
    /// Ages in seconds.
    older: Option<u64>,
    newer: Option<u64>,
    online: Option<bool>,
    /// Parts of the query that made no sense, to show the user.
    pub problems: Vec<String>,
}

/// More words than this in one query are reported as problems.
pub const MAX_TERMS: usize = 16;

impl Term {
    /// The plain word to look for, if it is one.
    pub fn word(&self) -> Option<&str> {
        (!self.glob && !self.exclude).then_some(&self.pattern)
    }
}

impl Filter {
    /// Whether only files can match, going by more than their names.
    pub fn is_about_files(&self) -> bool {
        *self != Filter { terms: self.terms.clone(), problems: self.problems.clone(), ..Filter::default() }
    }

    pub fn parse(query: &str) -> Filter {
        let mut f = Filter::default();
        for token in tokens(query) {
            f.add(&token);
        }
        f
    }

    pub fn is_empty(&self) -> bool {
        *self == Filter { problems: self.problems.clone(), ..Filter::default() }
    }

    fn add(&mut self, raw: &str) {
        let token = raw.to_lowercase();
        let (exclude, t) = match token.strip_prefix(['-', '!']) {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, token.as_str()),
        };
        let mut problem = || self.problems.push(raw.to_owned());

        if let Some(v) = t.strip_prefix("older:").or(t.strip_prefix("age:>")) {
            return match parse_age(v) {
                Some(a) => self.older = Some(a),
                None => problem(),
            };
        }
        if let Some(v) = t.strip_prefix("newer:").or(t.strip_prefix("age:<")) {
            return match parse_age(v) {
                Some(a) => self.newer = Some(a),
                None => problem(),
            };
        }
        let sized = t.strip_prefix("size:").unwrap_or(t);
        if let Some(v) = sized.strip_prefix('>') {
            return match parse_size(v.trim_start_matches('=')) {
                Some(n) => self.min = Some(n),
                None => problem(),
            };
        }
        if let Some(v) = sized.strip_prefix('<') {
            return match parse_size(v.trim_start_matches('=')) {
                Some(n) => self.max = Some(n),
                None => problem(),
            };
        }
        if t.starts_with("size:") || t.starts_with("age:") {
            return problem();
        }
        if let Some(v) = t.strip_prefix("type:") {
            for word in v.split(',') {
                match Category::from_keyword(word) {
                    Some(c) if exclude => self.cats |= !(1 << c as u16) & ALL_CATS,
                    Some(c) => self.cats |= 1 << c as u16,
                    None => return self.problems.push(raw.to_owned()),
                }
            }
            return;
        }
        if let Some(v) = t.strip_prefix("is:") {
            return match v {
                "online" => self.online = Some(!exclude),
                "local" => self.online = Some(exclude),
                _ => problem(),
            };
        }
        let list = t.strip_prefix("ext:").or_else(|| {
            let e = t.strip_prefix("*.").or(t.strip_prefix('.'))?;
            (!e.is_empty() && !e.contains(['*', '?', '.'])).then_some(e)
        });
        if let Some(list) = list {
            let into = if exclude { &mut self.not_exts } else { &mut self.exts };
            into.extend(list.split(',').map(|e| e.trim_start_matches(['*', '.']).to_owned()).filter(|e| !e.is_empty()));
            return;
        }
        if self.terms.len() == MAX_TERMS {
            return problem();
        }
        self.terms.push(Term { glob: t.contains(['*', '?']), pattern: t.to_owned(), exclude });
    }

    /// Bit `i` is set if term `i` matches this name.
    pub fn match_terms(&self, name: &str) -> u32 {
        let mut bits = 0;
        for (i, t) in self.terms.iter().enumerate() {
            let hit = if t.glob { glob(&t.pattern, name) } else { contains(name, &t.pattern) };
            bits |= (hit as u32) << i;
        }
        bits
    }

    /// Whether the collected term bits (own and inherited) satisfy the query.
    pub fn terms_ok(&self, bits: u32) -> bool {
        self.terms.iter().enumerate().all(|(i, t)| (bits >> i & 1 == 1) != t.exclude)
    }

    /// Everything except the name terms. `size` is in the shown metric.
    pub fn matches_file(&self, n: &Node, ext: &str, size: u64, now: u32) -> bool {
        self.matches(n.cat, ext, n.flags, n.mtime, size, now)
    }

    /// The same, for a file known by its facts alone.
    pub fn matches(&self, cat: Category, ext: &str, flags: u16, mtime: u32, size: u64, now: u32) -> bool {
        if (!self.exts.is_empty() || self.cats != 0)
            && !(self.exts.iter().any(|e| e == ext) || self.cats >> cat as u16 & 1 == 1)
        {
            return false;
        }
        if self.not_exts.iter().any(|e| e == ext) {
            return false;
        }
        if self.min.is_some_and(|m| size < m) || self.max.is_some_and(|m| size > m) {
            return false;
        }
        if let Some(online) = self.online
            && (flags & flag::ONLINE != 0) != online
        {
            return false;
        }
        if self.older.is_some() || self.newer.is_some() {
            if mtime == 0 {
                return false;
            }
            let age = now.saturating_sub(mtime) as u64;
            if self.older.is_some_and(|a| age < a) || self.newer.is_some_and(|a| age > a) {
                return false;
            }
        }
        true
    }
}

const ALL_CATS: u16 = (1 << crate::category::CATEGORY_COUNT) - 1;

/// Splits on spaces, keeping quoted parts together.
pub fn tokens(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in query.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Replaces every token for which `is_same_kind` holds with `new` (or removes it).
pub fn replace_token(query: &str, is_same_kind: impl Fn(&str) -> bool, new: Option<&str>) -> String {
    let mut parts: Vec<String> = tokens(query)
        .into_iter()
        .filter(|t| !is_same_kind(&t.to_lowercase()))
        .map(|t| if t.contains(char::is_whitespace) { format!("\"{t}\"") } else { t })
        .collect();
    parts.extend(new.map(str::to_owned));
    parts.join(" ")
}

pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let n: f64 = s[..split].parse().ok()?;
    let unit = match s[split..].trim() {
        "" | "b" => 0,
        "k" | "kb" | "kib" => 1,
        "m" | "mb" | "mib" => 2,
        "g" | "gb" | "gib" => 3,
        "t" | "tb" | "tib" => 4,
        _ => return None,
    };
    Some((n * 1024f64.powi(unit)) as u64)
}

/// Seconds. `m` is months, since file ages in minutes are rarely useful.
pub fn parse_age(s: &str) -> Option<u64> {
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: u64 = s[..split].parse().ok()?;
    let unit = match &s[split..] {
        "h" => 3600,
        "" | "d" => 86_400,
        "w" => 7 * 86_400,
        "m" | "mo" => 30 * 86_400,
        "y" => 365 * 86_400,
        _ => return None,
    };
    n.checked_mul(unit)
}

/// Case-insensitive substring test; `needle` is already lower case.
fn contains(hay: &str, needle: &str) -> bool {
    if hay.is_ascii() {
        let (h, n) = (hay.as_bytes(), needle.as_bytes());
        n.is_empty() || h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    } else {
        hay.to_lowercase().contains(needle)
    }
}

/// Case-insensitive `*` and `?` match over the whole name.
fn glob(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = name.to_lowercase().chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(parse_size("1.5gb"), Some(1_610_612_736));
        assert_eq!(parse_size("10"), Some(10));
        assert_eq!(parse_size("10xb"), None);
        assert_eq!(parse_age("2w"), Some(14 * 86_400));
        assert_eq!(parse_age("y"), None);
    }

    #[test]
    fn globbing() {
        assert!(glob("img_*.j?g", "IMG_0042.JPG"));
        assert!(glob("*", ""));
        assert!(!glob("a*b", "abc"));
        assert!(glob("a*b*c", "axxbyybzc"));
    }

    #[test]
    fn substring_ignores_case_beyond_ascii() {
        assert!(contains("ÜBUNG.txt", "übung"));
        assert!(contains("ReadMe.md", "readme"));
        assert!(!contains("ab", "abc"));
    }

    #[test]
    fn bad_tokens_are_reported_not_applied() {
        let f = Filter::parse(">huge older:soon type:nope");
        assert_eq!(f.problems.len(), 3);
        assert!(f.is_empty());
    }

    #[test]
    fn quotes_and_replacement() {
        assert_eq!(tokens(r#"a "b c" d"#), ["a", "b c", "d"]);
        let q = replace_token(r#""my trip" >10mb x"#, |t| t.starts_with('>'), Some(">1gb"));
        assert_eq!(q, r#""my trip" x >1gb"#);
    }
}
