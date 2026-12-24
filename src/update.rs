//! Finds, downloads and installs a newer version from the project's GitHub page.
//!
//! Nothing here runs unless the person asks. A download is only used if its size
//! and SHA-256 are the ones GitHub lists for it.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const PAGE: &str = "https://github.com/sauravtiwari43/sauravscope/releases/latest";
const LATEST: &str = "https://api.github.com/repos/sauravtiwari43/sauravscope/releases/latest";
const FILES: &str = "https://github.com/sauravtiwari43/sauravscope/releases/download/";
/// Far more than any version so far.
const MAX_SIZE: u64 = 200 << 20;

/// How this copy was installed, which decides what replaces it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Setup,
    Portable,
    Mac,
}

impl Kind {
    fn file(self, version: &str) -> String {
        match self {
            Kind::Setup => format!("SauravScope-Setup-{version}.exe"),
            Kind::Portable => format!("SauravScope-{version}-portable.zip"),
            Kind::Mac => format!("SauravScope-{version}-macos-portable.zip"),
        }
    }

    pub fn current() -> Kind {
        if cfg!(target_os = "macos") {
            return Kind::Mac;
        }
        let beside = |name| std::env::current_exe().is_ok_and(|e| e.with_file_name(name).exists());
        if beside("unins000.exe") { Kind::Setup } else { Kind::Portable }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    url: String,
    name: String,
    pub size: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// None if the file for this system is not there yet.
    pub asset: Option<Asset>,
}

/// Whether version `a` comes after `b`.
pub fn is_newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u32>()).collect::<Result<Vec<_>, _>>();
    matches!((parts(a), parts(b)), (Ok(a), Ok(b)) if a > b)
}

fn parse_release(text: &str, kind: Kind) -> Option<Release> {
    let j = Json::parse(text)?;
    let version = j.get("tag_name")?.text()?.trim_start_matches('v').to_owned();
    // It becomes part of a file name.
    if !version.chars().all(|c| c.is_ascii_digit() || c == '.') || version.is_empty() {
        return None;
    }
    let name = kind.file(&version);
    let asset = j.get("assets")?.list()?.iter().find_map(|a| {
        let url = a.get("browser_download_url")?.text()?;
        let digest = a.get("digest")?.text()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let size = a.get("size")?.number()? as u64;
        let good = a.get("name")?.text()? == name
            && url == format!("{FILES}v{version}/{name}")
            && digest.len() == 64
            && (1..=MAX_SIZE).contains(&size);
        good.then(|| Asset { url: url.to_owned(), name: name.clone(), size, sha256: digest })
    });
    let notes = j.get("body").and_then(Json::text).unwrap_or_default().replace("\r\n", "\n");
    Some(Release { version, notes, asset })
}

/// Fetches an address with the curl that comes with the system, over HTTPS only.
fn curl(url: &str, into: Option<&Path>, seconds: u32) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let mut c = Command::new(format!(r"{root}\System32\curl.exe"));
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut c = Command::new("/usr/bin/curl");
    // -q: settings of the person's own curl do not apply here.
    c.args(["-q", "-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15"]);
    c.args(["--max-time", &seconds.to_string(), "--max-filesize", &MAX_SIZE.to_string(), "-A", "SauravScope"]);
    if let Some(file) = into {
        c.arg("-o").arg(file);
    }
    let out = c.arg(url).output().map_err(|_| "This system has no curl, which updating needs.".to_owned())?;
    match out.status.code() {
        Some(0) => Ok(out.stdout),
        Some(6 | 7 | 28) => Err("GitHub could not be reached. Check the internet connection.".into()),
        Some(22) => Err("GitHub did not answer as expected. Try again later.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
    }
}

/// The newest version, whether or not it is newer than this one.
pub fn latest(kind: Kind) -> Result<Release, String> {
    let text = curl(LATEST, None, 30)?;
    parse_release(&String::from_utf8_lossy(&text), kind)
        .ok_or_else(|| "GitHub's answer could not be understood.".to_owned())
}

/// Where the download goes. Its size tells the progress.
pub fn download_path(a: &Asset) -> Option<PathBuf> {
    Some(crate::os::cache_dir()?.join("update").join(&a.name))
}

pub fn download(a: &Asset) -> Result<PathBuf, String> {
    let file = download_path(a).ok_or("There is no place for the download.")?;
    let fail = |e: std::io::Error| format!("The download could not be saved. {e}");
    let dir = file.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(fail)?;
    let _ = std::fs::remove_file(&file);
    curl(&a.url, Some(&file), 1800)?;
    let data = std::fs::read(&file).map_err(fail)?;
    if data.len() as u64 != a.size || hex(&sha256(&data)) != a.sha256 {
        let _ = std::fs::remove_file(&file);
        return Err("The download was damaged on the way. Try again.".into());
    }
    Ok(file)
}

/// Puts the new version in place of this one. Returns what to start once this
/// copy has ended.
pub fn install(kind: Kind, file: &Path) -> Result<Command, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match kind {
        Kind::Setup => {
            let mut c = Command::new(file);
            c.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/UPDATE=1"]);
            Ok(c)
        }
        Kind::Portable => {
            let dir = file.parent().unwrap();
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let mut tar = Command::new(format!(r"{root}\System32\tar.exe"));
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut tar, 0x0800_0000);
            let done = tar.arg("-xf").arg(file).arg("-C").arg(dir).arg("sauravscope.exe").status();
            let new = dir.join("sauravscope.exe");
            if !done.is_ok_and(|s| s.success()) || !new.exists() {
                return Err("The download could not be unpacked.".into());
            }
            swap(&exe, &new)?;
            Ok(Command::new(&exe))
        }
        Kind::Mac => {
            // The app is the folder around Contents/MacOS/SauravScope.
            let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app"));
            let app = app.ok_or("This copy is not a normal app, so it can not be replaced.")?;
            let dir = file.with_extension("");
            let _ = std::fs::remove_dir_all(&dir);
            let run = |name: &str, args: &[&std::ffi::OsStr]| {
                Command::new(name).args(args).output().is_ok_and(|o| o.status.success())
            };
            if !run("/usr/bin/ditto", &["-xk".as_ref(), file.as_ref(), dir.as_ref()]) {
                return Err("The download could not be unpacked.".into());
            }
            let new = dir.join("SauravScope.app");
            if !run("/usr/bin/codesign", &["--verify".as_ref(), "--strict".as_ref(), new.as_ref()]) {
                return Err("The new version is damaged.".into());
            }
            swap(app, &new)?;
            let mut c = Command::new("/usr/bin/open");
            c.arg("-n").arg(app);
            Ok(c)
        }
    }
}

fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".old");
    path.with_file_name(name)
}

/// Replaces `old` with `new`. If that fails, `old` is back where it was.
fn swap(old: &Path, new: &Path) -> Result<(), String> {
    let aside = beside(old);
    let _ = std::fs::remove_file(&aside);
    let _ = std::fs::remove_dir_all(&aside);
    let fail = |e: std::io::Error| format!("The app's folder can not be changed. {e}");
    // A running program can be renamed, though not replaced.
    std::fs::rename(old, &aside).map_err(fail)?;
    let moved = std::fs::rename(new, old).or_else(|e| {
        // The download may be on another drive.
        if new.is_file() { std::fs::copy(new, old).map(drop) } else { copy_folder(new, old).map_err(|_| e) }
    });
    moved.map_err(|e| {
        let _ = std::fs::remove_file(old);
        let _ = std::fs::remove_dir_all(old);
        let _ = std::fs::rename(&aside, old);
        fail(e)
    })
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    let ok = Command::new("/usr/bin/ditto").arg(from).arg(to).status()?.success();
    if ok { Ok(()) } else { Err(std::io::Error::other("copy failed")) }
}

/// Removes what an update left behind.
pub fn tidy() {
    if let Ok(exe) = std::env::current_exe() {
        if cfg!(target_os = "macos") {
            if let Some(app) = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app")) {
                let _ = std::fs::remove_dir_all(beside(app));
            }
        } else {
            let _ = std::fs::remove_file(beside(&exe));
        }
    }
    if let Some(dir) = crate::os::cache_dir() {
        let _ = std::fs::remove_dir_all(dir.join("update"));
    }
}

// ---- small tools ----

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    // The constants are the first bits of the roots of the first primes.
    let primes: Vec<u32> =
        (2u32..).filter(|n| (2..*n).take_while(|d| d * d <= *n).all(|d| n % d != 0)).take(64).collect();
    // Whole-number roots, as floating point is not exact enough: the largest x
    // with x^k <= p * 2^(32k) has the fraction in its low 32 bits.
    let root = |p: u32, k: u32| {
        let (mut lo, mut hi) = (0u128, 1u128 << 37);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if mid.pow(k) <= (p as u128) << (32 * k) { lo = mid } else { hi = mid }
        }
        lo as u32
    };
    let k: Vec<u32> = primes.iter().map(|&p| root(p, 3)).collect();
    let mut h: Vec<u32> = primes[..8].iter().map(|&p| root(p, 2)).collect();

    let mut tail = data[data.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in data.as_chunks::<64>().0.iter().chain(tail.as_chunks::<64>().0) {
        let mut w = [0u32; 64];
        for (i, b) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*b);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v: [u32; 8] = h[..].try_into().unwrap();
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v = [t1.wrapping_add(s0).wrapping_add(maj), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        h.iter_mut().zip(v).for_each(|(a, b)| *a = a.wrapping_add(b));
    }
    let mut out = [0; 32];
    out.as_chunks_mut::<4>().0.iter_mut().zip(h).for_each(|(o, x)| *o = x.to_be_bytes());
    out
}

enum Json {
    Other,
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str) -> Option<Json> {
        let mut rest = text;
        let v = value(&mut rest, 0)?;
        rest.trim().is_empty().then_some(v)
    }
    fn get(&self, key: &str) -> Option<&Json> {
        let Json::Map(m) = self else { return None };
        m.iter().find(|x| x.0 == key).map(|x| &x.1)
    }
    fn text(&self) -> Option<&str> {
        if let Json::Text(s) = self { Some(s) } else { None }
    }
    fn number(&self) -> Option<f64> {
        if let Json::Number(n) = self { Some(*n) } else { None }
    }
    fn list(&self) -> Option<&[Json]> {
        if let Json::List(l) = self { Some(l) } else { None }
    }
}

fn eat(s: &mut &str, c: char) -> bool {
    let t = s.trim_start();
    *s = t.strip_prefix(c).unwrap_or(t);
    s.len() < t.len()
}

fn value(s: &mut &str, depth: u32) -> Option<Json> {
    if depth > 32 {
        return None;
    }
    if eat(s, '{') {
        let mut m = Vec::new();
        while !eat(s, '}') {
            if !m.is_empty() && !eat(s, ',') {
                return None;
            }
            let key = eat(s, '"').then(|| string(s))??;
            m.push((key, eat(s, ':').then(|| value(s, depth + 1))??));
        }
        return Some(Json::Map(m));
    }
    if eat(s, '[') {
        let mut l = Vec::new();
        while !eat(s, ']') {
            if !l.is_empty() && !eat(s, ',') {
                return None;
            }
            l.push(value(s, depth + 1)?);
        }
        return Some(Json::List(l));
    }
    if eat(s, '"') {
        return string(s).map(Json::Text);
    }
    let end = s.find([',', '}', ']']).unwrap_or(s.len());
    let word = s[..end].trim();
    *s = &s[end..];
    match word {
        "true" | "false" | "null" => Some(Json::Other),
        n => n.parse().ok().map(Json::Number),
    }
}

/// The rest of a string whose opening quote was read.
fn string(s: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    let four = |chars: &mut std::str::Chars| {
        let t = chars.as_str().get(..4)?;
        *chars = chars.as_str()[4..].chars();
        u16::from_str_radix(t, 16).ok()
    };
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' | 'f' => {}
                'u' => {
                    let mut units = vec![four(&mut chars)?];
                    if (0xd800..0xdc00).contains(&units[0]) && chars.as_str().starts_with("\\u") {
                        chars.nth(1);
                        units.push(four(&mut chars)?);
                    }
                    out.push_str(&String::from_utf16_lossy(&units));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    *s = chars.as_str();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        for (a, b) in [("0.3.0", "0.2.9"), ("0.10.0", "0.9.0"), ("1.0.0", "0.99.0"), ("0.3.0.1", "0.3.0")] {
            assert!(is_newer(a, b) && !is_newer(b, a), "{a} {b}");
        }
        assert!(!is_newer("0.3.0", "0.3.0") && !is_newer("x", "0.1") && !is_newer("", "0.1"));
    }

    #[test]
    fn checksums() {
        let sum = |s: &[u8]| hex(&sha256(s));
        assert_eq!(sum(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sum(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sum(&vec![b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    fn answer(url: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name": "v0.3.0", "draft": false, "body": "New\r\n\u00e9 \ud83d\ude00 \"x\"", "author": {{"id": -1.5e3, "x": null}},
            "assets": [{{"name": "other", "size": 1}}, {{"name": "SauravScope-Setup-0.3.0.exe", "size": 4893765,
            "digest": "{digest}", "browser_download_url": "{url}"}}]}}"#
        )
    }

    #[test]
    fn reads_what_github_says() {
        let url = format!("{FILES}v0.3.0/SauravScope-Setup-0.3.0.exe");
        let sum = format!("sha256:{}", "ab".repeat(32));
        let r = parse_release(&answer(&url, &sum), Kind::Setup).unwrap();
        assert_eq!((r.version.as_str(), r.notes.as_str()), ("0.3.0", "New\né 😀 \"x\""));
        assert_eq!(r.asset.unwrap().size, 4_893_765);
        // Not there yet, from elsewhere, or without a checksum: nothing to use.
        assert_eq!(parse_release(&answer(&url, &sum), Kind::Portable).unwrap().asset, None);
        let elsewhere = url.replace("sauravtiwari43", "someone");
        assert_eq!(parse_release(&answer(&elsewhere, &sum), Kind::Setup).unwrap().asset, None);
        assert_eq!(parse_release(&answer(&url, ""), Kind::Setup).unwrap().asset, None);
        assert!(parse_release(&answer(&url, &sum).replace("v0.3.0\"", "v../x\""), Kind::Setup).is_none());
        // Cut off anywhere, it is refused and never panics.
        let whole = answer(&url, &sum);
        for (i, _) in whole.char_indices() {
            assert!(parse_release(&whole[..i], Kind::Setup).is_none());
        }
        assert!(Json::parse(&"[".repeat(100_000)).is_none());
    }

    #[test]
    fn a_failed_swap_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("sauravscope-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join("app"), dir.join("new"));
        std::fs::write(&old, "1").unwrap();
        assert!(swap(&old, &new).is_err());
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "1");
        std::fs::write(&new, "2").unwrap();
        swap(&old, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "2");
        assert_eq!(std::fs::read_to_string(beside(&old)).unwrap(), "1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
