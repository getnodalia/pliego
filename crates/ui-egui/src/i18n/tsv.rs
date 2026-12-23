//! Catalogs kept as `English<TAB>translation` lines, one file per language. `\n`, `\t` and `\\`
//! are escapes, `\s` is a space at the end of a field and `\h` a `#` at the start of a line.

use std::{collections::HashMap, sync::OnceLock};

/// (language code, file contents).
pub(super) const CATALOGS: &[(&str, &str)] = &[
    ("bg", include_str!("bg.tsv")),
    ("bs", include_str!("bs.tsv")),
    ("da", include_str!("da.tsv")),
    ("fi", include_str!("fi.tsv")),
    ("he", include_str!("he.tsv")),
    ("id", include_str!("id.tsv")),
    ("ko", include_str!("ko.tsv")),
    ("nb", include_str!("nb.tsv")),
    ("nl", include_str!("nl.tsv")),
    ("ro", include_str!("ro.tsv")),
    ("sr", include_str!("sr.tsv")),
    ("tr", include_str!("tr.tsv")),
    ("vi", include_str!("vi.tsv")),
    ("zh-tw", include_str!("zh_tw.tsv")),
];

fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('s') => out.push(' '),
            Some('h') => out.push('#'),
            Some('\\') => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

/// The rows of one catalog; comment lines and lines without a tab are skipped.
pub(super) fn parse(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .map(|(english, translation)| (unescape(english), unescape(translation)))
        .collect()
}

/// The translation of `s` in `lang`, if that language has a TSV catalog with a row for it.
pub(super) fn get(lang: &str, s: &str) -> Option<&'static str> {
    static CACHE: OnceLock<HashMap<&str, HashMap<String, String>>> = OnceLock::new();
    CACHE
        .get_or_init(|| CATALOGS.iter().map(|(code, text)| (*code, parse(text).into_iter().collect())).collect())
        .get(lang)?
        .get(s)
        .map(String::as_str)
}
