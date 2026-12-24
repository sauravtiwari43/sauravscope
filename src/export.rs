//! Writes a list of files and folders that any spreadsheet can open.

use crate::analysis::Weights;
use crate::tree::{Metric, NodeId, Tree, flag};
use parking_lot::RwLock;
use std::cmp::Reverse;
use std::io::{self, Write};

/// What fits on one sheet, less the row of headings.
pub const MAX_ROWS: usize = 1_048_575;

pub struct Written {
    pub rows: usize,
    /// Smallest items left out because the sheet was full.
    pub left_out: usize,
}

/// Everything inside `view`, largest first. With a filter, only matching files.
pub fn csv(
    tree: &RwLock<Tree>,
    view: NodeId,
    metric: Metric,
    weights: Option<&Weights>,
    out: &mut impl Write,
) -> io::Result<Written> {
    let mut ids: Vec<(u64, NodeId)> = Vec::new();
    {
        let t = tree.read();
        let mut stack: Vec<NodeId> = t.node(view).children().collect();
        while let Some(i) = stack.pop() {
            let n = t.node(i);
            if n.has(flag::REMOVED) {
                continue;
            }
            stack.extend(n.children());
            let shown = match weights {
                Some(w) => !n.is_dir() && w.files.get(i as usize).is_some_and(|&f| f > 0),
                None => true,
            };
            if shown {
                ids.push((n.bytes(metric), i));
            }
        }
    }
    ids.sort_unstable_by_key(|&(b, i)| (Reverse(b), i));
    let total = ids.len();
    ids.truncate(MAX_ROWS);
    // The mark tells Excel that the text is UTF-8.
    out.write_all(
        "\u{feff}Name,Kind,File size (bytes),Space on disk (bytes),Files inside,Last changed (UTC),Folder\r\n"
            .as_bytes(),
    )?;
    let mut text = String::new();
    for part in ids.chunks(4096) {
        text.clear();
        // Never hold the tree while waiting for a disk.
        let t = tree.read();
        for &(_, i) in part {
            let n = t.node(i);
            let kind = if n.has(flag::LINK) {
                "Link"
            } else if n.is_dir() {
                "Folder"
            } else {
                n.cat.label()
            };
            let inside = if n.is_dir() { n.files.to_string() } else { String::new() };
            field(&mut text, t.name(i));
            text += &format!(",{kind},{},{},{inside},{},", n.size, n.alloc, date(n.mtime));
            field(&mut text, &t.path(n.parent));
            text += "\r\n";
        }
        drop(t);
        out.write_all(text.as_bytes())?;
    }
    out.flush()?;
    Ok(Written { rows: ids.len(), left_out: total - ids.len() })
}

/// Quotes a value where needed. A name that a spreadsheet would run as a
/// formula gets a leading apostrophe, which makes it plain text.
fn field(out: &mut String, s: &str) {
    let formula = s.starts_with(['=', '+', '-', '@', '\t', '\r']);
    if formula || s.contains(['"', ',', '\n', '\r']) {
        out.push('"');
        if formula {
            out.push('\'');
        }
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

fn date(secs: u32) -> String {
    if secs == 0 {
        return String::new();
    }
    // Days to a calendar date, counting years from March so leap days come last.
    let z = secs as u64 / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as u64;
    let s = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", s / 3600, s / 60 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "");
        assert_eq!(date(951_782_400), "2000-02-29 00:00");
        assert_eq!(date(1_735_689_599), "2024-12-31 23:59");
        assert_eq!(date(4_102_444_800), "2100-01-01 00:00");
    }

    #[test]
    fn quoting() {
        let q = |s| {
            let mut o = String::new();
            field(&mut o, s);
            o
        };
        assert_eq!(q("plain.txt"), "plain.txt");
        assert_eq!(q("a,b.txt"), "\"a,b.txt\"");
        assert_eq!(q("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(q("=HYPERLINK(1)"), "\"'=HYPERLINK(1)\"");
        assert_eq!(q("-backup"), "\"'-backup\"");
    }
}
