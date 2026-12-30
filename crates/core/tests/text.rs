//! Checks the language files against the English one, and the names in the program against both.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use loopwin_core::text::{LANGUAGES, pick, read};

fn lines(file: &str) -> Vec<&str> {
    file.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

/// Words in braces, which are filled in.
fn filled_in(text: &str) -> BTreeSet<&str> {
    text.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect()
}

#[test]
fn every_line_is_a_name_and_a_text() {
    for (code, file) in LANGUAGES {
        let mut names = BTreeSet::new();
        for line in lines(file) {
            let (name, text) = line.split_once(" = ").unwrap_or_else(|| panic!("{code}: {line}"));
            assert!(!text.trim().is_empty(), "{code}: {name} is empty");
            assert!(names.insert(name), "{code}: {name} is there twice");
        }
    }
}

#[test]
fn every_language_has_all_texts() {
    let english = read(LANGUAGES[0].1);
    for (code, file) in &LANGUAGES[1..] {
        let texts = read(file);
        for (name, text) in &english {
            let translated = texts.get(name).unwrap_or_else(|| panic!("{code} has no {name}"));
            assert_eq!(filled_in(text), filled_in(translated), "{code}: the words in braces of {name}");
        }
        for name in texts.keys() {
            assert!(english.contains_key(name), "{code} has {name}, which is not in English");
        }
    }
}

/// Names that the program puts together, such as `action.LeftHalf`.
const FAMILIES: [&str; 10] =
    ["action.", "anchor.", "group.", "key.", "language.", "mouse.", "preset.", "side.", "speed.", "page."];

#[test]
fn the_program_uses_exactly_these_texts() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut code = String::new();
    for folder in ["app/src", "app/src/ui", "core/src"] {
        for file in fs::read_dir(crates.join(folder)).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|e| e == "rs") {
                code += &fs::read_to_string(path).unwrap();
            }
        }
    }
    let english = read(LANGUAGES[0].1);
    for part in ["t(\"", "tf(\""] {
        for (at, _) in code.match_indices(part) {
            let before = code[..at].chars().next_back().unwrap_or(' ');
            let name = code[at + part.len()..].split('"').next().unwrap();
            if !before.is_alphanumeric() && before != '_' {
                assert!(english.contains_key(name), "there is no text {name}");
            }
        }
    }
    for name in english.keys() {
        let used = FAMILIES.iter().any(|f| name.starts_with(f)) || code.contains(&format!("\"{name}\""));
        assert!(used, "nothing uses {name}");
    }
}

#[test]
fn follows_the_language_of_windows() {
    let picked = |chosen, system: &[&str]| pick(chosen, &system.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(picked("", &["en-US"]), "en");
    assert_eq!(picked("", &["zh-CN"]), "zh-Hans");
    assert_eq!(picked("", &["zh-Hans-HK"]), "zh-Hans");
    assert_eq!(picked("", &["zh-SG"]), "zh-Hans");
    assert_eq!(picked("", &["zh-TW"]), "zh-Hant");
    assert_eq!(picked("", &["zh-HK"]), "zh-Hant");
    assert_eq!(picked("", &["zh-Hant-TW"]), "zh-Hant");
    // The next one a person knows, and English if there is none
    assert_eq!(picked("", &["fr-CA", "zh-TW", "en-US"]), "zh-Hant");
    assert_eq!(picked("", &["fr-CA"]), "en");
    assert_eq!(picked("", &[]), "en");
    assert_eq!(picked("zh-Hant", &["en-US"]), "zh-Hant");
    // From a newer version, or typed by hand
    assert_eq!(picked("ja", &["zh-CN"]), "zh-Hans");
}
