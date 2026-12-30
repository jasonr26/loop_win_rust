//! The fonts of the settings window. They come with Windows, so that LoopWin doesn't have to bring any.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use eframe::egui::{FontData, FontDefinitions, FontFamily};

use super::strong;

/// The usual file, the bold one, and the number of the font in them.
type Font = (&'static str, &'static str, u32);

const LATIN: Font = ("segoeui.ttf", "seguisb.ttf", 0);
/// The first one that is there is used. The second fonts in the newer files are made for windows like this one.
const SIMPLIFIED: [Font; 3] =
    [("msyh.ttc", "msyhbd.ttc", 1), ("simsun.ttc", "simhei.ttf", 1), ("Deng.ttf", "Dengb.ttf", 0)];
const TRADITIONAL: [Font; 2] = [("msjh.ttc", "msjhbd.ttc", 1), ("mingliu.ttc", "mingliu.ttc", 1)];

static FOLDER: LazyLock<PathBuf> =
    LazyLock::new(|| std::env::var_os("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).unwrap_or_default());

fn is_there(font: &&Font) -> bool {
    FOLDER.join(font.0).exists()
}

/// The best font for a language that needs more than Latin letters. Each kind of Chinese can stand in for the other.
fn chinese(language: &str) -> Option<&'static Font> {
    let (best, other) = match language {
        "zh-Hant" => (TRADITIONAL.as_slice(), SIMPLIFIED.as_slice()),
        _ => (SIMPLIFIED.as_slice(), TRADITIONAL.as_slice()),
    };
    best.iter().chain(other).find(is_there)
}

/// Whether this PC can show the texts of a language.
pub fn can_show(language: &str) -> bool {
    static HAS_CHINESE: LazyLock<bool> = LazyLock::new(|| chinese("zh-Hans").is_some());
    !language.starts_with("zh") || *HAS_CHINESE
}

pub fn choose(language: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let built_in = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // Names of apps and languages can be Chinese in any language
    let order = match (chinese(language), language.starts_with("zh")) {
        (Some(font), true) => vec![font, &LATIN],
        (Some(font), false) => vec![&LATIN, font],
        (None, _) => vec![&LATIN],
    };
    let mut load = |file: &str, index: u32| {
        let name = format!("{file} {index}");
        if !fonts.font_data.contains_key(&name) {
            let bytes = std::fs::read(FOLDER.join(file)).ok()?;
            fonts.font_data.insert(name.clone(), Arc::new(FontData { index, ..FontData::from_owned(bytes) }));
        }
        Some(name)
    };
    let usual: Vec<String> = order.iter().filter_map(|f| load(f.0, f.2)).collect();
    // Files with a single font have it at 0
    let bold = load(order[0].1, if order[0].1.ends_with(".ttc") { order[0].2 } else { 0 });
    // Each one is used for the next too, in case that is missing
    let usual: Vec<String> = usual.into_iter().chain(built_in).collect();
    fonts.families.insert(strong(), bold.into_iter().chain(usual.clone()).collect());
    fonts.families.insert(FontFamily::Proportional, usual);
    fonts
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, FontId, RawInput};
    use loopwin_core::text;

    use super::*;

    /// Every letter of every text can be shown, with the fonts of this PC.
    #[test]
    fn shows_all_texts() {
        for (language, file) in text::LANGUAGES {
            if !can_show(language) {
                eprintln!("skipped: this PC has no font for {language}");
                continue;
            }
            eprintln!("{language}: {:?}", chinese(language));
            let context = Context::default();
            context.set_fonts(choose(language));
            let missing = |input: RawInput| {
                let mut missing = String::new();
                let mut output = context.run_ui(input, |ui| {
                    ui.ctx().fonts_mut(|fonts| {
                        for family in [FontFamily::Proportional, strong()] {
                            let font = FontId::new(14.0, family);
                            let texts = text::read(file).into_values().flat_map(str::chars);
                            missing.extend(texts.filter(|&c| !fonts.has_glyph(&font, c)));
                        }
                    });
                });
                output.textures_delta.clear();
                missing
            };
            assert_eq!(missing(RawInput::default()), "", "{language}");
        }
    }
}
