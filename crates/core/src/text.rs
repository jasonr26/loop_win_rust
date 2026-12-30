//! The texts that people see, in their language. They are in one file per language, in the folder `languages`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Every language with its file. The first one is used where another has no text.
pub const LANGUAGES: [(&str, &str); 3] = [
    ("en", include_str!("../../../languages/en.txt")),
    ("zh-Hans", include_str!("../../../languages/zh-Hans.txt")),
    ("zh-Hant", include_str!("../../../languages/zh-Hant.txt")),
];

type Texts = HashMap<&'static str, &'static str>;

static TEXTS: LazyLock<Vec<Texts>> = LazyLock::new(|| LANGUAGES.iter().map(|(_, file)| read(file)).collect());
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Reads the lines of a language file.
pub fn read(file: &'static str) -> Texts {
    let lines = file.lines().filter(|l| !l.starts_with('#'));
    lines.filter_map(|l| l.split_once(" = ")).map(|(name, text)| (name.trim(), text.trim())).collect()
}

/// The language to use for what a person chose, where nothing means the one of Windows.
pub fn pick(chosen: &str, system: &[String]) -> &'static str {
    let known = |code: &str| LANGUAGES.iter().map(|l| l.0).find(|l| l.eq_ignore_ascii_case(code));
    known(chosen).or_else(|| system.iter().find_map(|name| known(written(name)))).unwrap_or(LANGUAGES[0].0)
}

/// Turns a name that Windows uses, such as `zh-TW`, into the one of a file. For Chinese the script matters, and for the
/// others only the language.
fn written(name: &str) -> &str {
    let mut parts = name.split('-');
    let language = parts.next().unwrap_or_default();
    if !language.eq_ignore_ascii_case("zh") {
        return language;
    }
    let is_traditional =
        |p: &str| ["hant", "tw", "hk", "mo"].iter().any(|t| p.eq_ignore_ascii_case(t));
    let is_simplified = |p: &str| p.eq_ignore_ascii_case("hans");
    // The script comes before the country, as in zh-Hans-HK
    match parts.find(|p| is_traditional(p) || is_simplified(p)) {
        Some(p) if is_traditional(p) => "zh-Hant",
        _ => "zh-Hans",
    }
}

pub fn set_language(code: &str) {
    let found = LANGUAGES.iter().position(|(l, _)| *l == code);
    CURRENT.store(found.unwrap_or(0), Ordering::Relaxed);
}

pub fn language() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].0
}

/// The name of a language in that language.
pub fn name_of(code: &str) -> &'static str {
    let found = LANGUAGES.iter().position(|(l, _)| *l == code);
    found.and_then(|i| TEXTS[i].get("language.name").copied()).unwrap_or_default()
}

/// A text, or `None` if no language has it.
pub fn find(name: &str) -> Option<&'static str> {
    let current = &TEXTS[CURRENT.load(Ordering::Relaxed)];
    current.get(name).or_else(|| TEXTS[0].get(name)).copied()
}

/// A text by its name in the language files.
pub fn t(name: &str) -> &'static str {
    find(name).unwrap_or_else(|| {
        debug_assert!(false, "no text for {name}");
        "?"
    })
}

/// A text with something filled in, such as `{version}`.
pub fn tf(name: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut text = t(name).to_owned();
    for (what, value) in values {
        text = text.replace(&format!("{{{what}}}"), &value.to_string());
    }
    text
}

/// Keys such as `Ctrl + Left`, as people call them. Settings keep the English names.
pub fn keys(chord: &str) -> String {
    chord.split(" + ").map(key).collect::<Vec<_>>().join(" + ")
}

/// One key or mouse button. Letters, numbers and the like are the same in every language.
pub fn key(name: &str) -> &str {
    find(&format!("key.{name}")).unwrap_or(name)
}
