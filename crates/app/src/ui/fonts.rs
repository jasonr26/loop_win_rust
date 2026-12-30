//! The fonts of the settings window. Latin letters use the font of Windows. Chinese has its own, Noto Sans (Source Han
//! Sans), because the two Chinese fonts of Windows don't look alike, and the bold one is heavy.
//!
//! The files have only the letters of LoopWin's own texts, which keeps them small. `packaging/fonts.py` makes them.
//! Other letters, such as in names of apps, come from the fonts of Windows.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use eframe::egui::{FontData, FontDefinitions, FontFamily};

use super::strong;

/// For normal text and for headings.
type Pair = [(&'static str, &'static [u8]); 2];

macro_rules! own {
    ($language:literal) => {
        [
            ($language, include_bytes!(concat!("../../fonts/", $language, "-regular.ttf"))),
            (concat!($language, " bold"), include_bytes!(concat!("../../fonts/", $language, "-semibold.ttf"))),
        ]
    };
}
const SIMPLIFIED: Pair = own!("zh-Hans");
const TRADITIONAL: Pair = own!("zh-Hant");
pub const BOLD: [&[u8]; 2] = [SIMPLIFIED[1].1, TRADITIONAL[1].1];

/// A file of Windows, and the number of the font in it.
type File = (&'static str, u32);

const LATIN: File = ("segoeui.ttf", 0);
const LATIN_BOLD: File = ("seguisb.ttf", 0);
/// The first one that is there is used, for Traditional from the end. The second fonts in the newer files are made for
/// windows like this one.
const CHINESE: [File; 5] = [("msyh.ttc", 1), ("simsun.ttc", 1), ("Deng.ttf", 0), ("mingliu.ttc", 1), ("msjh.ttc", 1)];

static FOLDER: LazyLock<PathBuf> =
    LazyLock::new(|| std::env::var_os("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).unwrap_or_default());

pub fn choose(language: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let built_in = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut add = |pair: Pair| {
        pair.map(|(name, bytes)| {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
            name.to_owned()
        })
    };
    let (simplified, traditional) = (add(SIMPLIFIED), add(TRADITIONAL));
    // The list of languages needs both
    let ([usual, bold], [other, _]) =
        if language == "zh-Hant" { (traditional, simplified) } else { (simplified, traditional) };
    let mut load = |(file, index): File| {
        let bytes = std::fs::read(FOLDER.join(file)).ok()?;
        fonts.font_data.insert(file.into(), Arc::new(FontData { index, ..FontData::from_owned(bytes) }));
        Some(file.to_owned())
    };
    let (latin, latin_bold) = (load(LATIN), load(LATIN_BOLD));
    let is_there = |file: &File| FOLDER.join(file.0).exists();
    let chinese = match language {
        "zh-Hant" => CHINESE.into_iter().rev().find(is_there),
        _ => CHINESE.into_iter().find(is_there),
    };
    let others: Vec<String> = std::iter::once(other).chain(chinese.and_then(load)).chain(built_in).collect();
    let order = |own: String, latin: Option<String>| match language.starts_with("zh") {
        true => std::iter::once(own).chain(latin).collect::<Vec<_>>(),
        false => latin.into_iter().chain([own]).collect(),
    };
    let usual = order(usual, latin);
    let bold = order(bold, latin_bold).into_iter().chain(usual.clone()).chain(others.clone()).collect();
    fonts.families.insert(strong(), bold);
    fonts.families.insert(FontFamily::Proportional, usual.into_iter().chain(others).collect());
    fonts
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, FontId, RawInput};
    use loopwin_core::text;

    use super::*;

    /// The letters that a font of LoopWin lacks, of the texts of a language.
    fn missing(font: &'static [u8], file: &'static str) -> String {
        let mut fonts = FontDefinitions::empty();
        fonts.font_data.insert("own".into(), Arc::new(FontData::from_static(font)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.insert(family, vec!["own".into()]);
        }
        let context = Context::default();
        context.set_fonts(fonts);
        let mut missing = String::new();
        let mut output = context.run_ui(RawInput::default(), |ui| {
            ui.ctx().fonts_mut(|fonts| {
                let letters = text::read(file).into_values().flat_map(str::chars);
                missing.extend(letters.filter(|&c| !fonts.has_glyph(&FontId::proportional(14.0), c)));
            });
        });
        output.textures_delta.clear();
        missing
    }

    #[test]
    fn own_fonts_have_all_letters() {
        for (language, file) in text::LANGUAGES {
            let own = match language {
                "zh-Hans" => SIMPLIFIED,
                "zh-Hant" => TRADITIONAL,
                _ => continue,
            };
            for (name, bytes) in own {
                assert_eq!(missing(bytes, file), "", "{name}: run packaging/fonts.py to add these letters");
            }
        }
    }
}
