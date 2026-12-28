//! The colors of the menu: from Windows, from the wallpaper, or picked by hand.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use loopwin_core::settings::{AccentSource, Settings};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};

use crate::paint::Paint;
use crate::shared::lock;
use crate::win;

type Rgb = [u8; 3];

/// For when Windows doesn't say.
const DEFAULT: Rgb = [0, 120, 212];

struct Wallpaper {
    file: PathBuf,
    changed: Option<SystemTime>,
    colors: Option<(Rgb, Rgb)>,
}

/// The last wallpaper that was looked at.
static WALLPAPER: Mutex<Option<Wallpaper>> = Mutex::new(None);

pub fn paint(settings: &Settings) -> Paint {
    let system = || win::system_accent().unwrap_or(DEFAULT);
    let (start, second) = match settings.accent_source {
        AccentSource::Custom => (settings.accent, settings.gradient),
        AccentSource::Wallpaper => match lock(&WALLPAPER).as_ref().and_then(|w| w.colors) {
            Some(colors) => colors,
            None => (system(), companion(system())),
        },
        AccentSource::System => (system(), companion(system())),
    };
    Paint { start, end: if settings.use_gradient { second } else { start } }
}

/// Looks at the wallpaper again if its colors are in use.
pub fn refresh(settings: &Settings) {
    if settings.accent_source == AccentSource::Wallpaper {
        look_at_wallpaper();
    }
}

/// Reads the wallpaper if it changed. Large pictures take a moment, so this happens on another thread.
pub fn look_at_wallpaper() {
    std::thread::spawn(|| {
        let Some(file) = wallpaper_file() else { return };
        let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        let known = lock(&WALLPAPER).as_ref().is_some_and(|w| w.file == file && w.changed == changed);
        if !known {
            let colors = read_colors(&file);
            *lock(&WALLPAPER) = Some(Wallpaper { file, changed, colors });
        }
    });
}

fn wallpaper_file() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: the length describes `buffer`
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, 1024, buffer.as_mut_ptr().cast(), 0) };
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(0);
    let chosen = PathBuf::from(String::from_utf16_lossy(&buffer[..length]));
    // Windows keeps a copy that is always in a common format
    let copy = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    [copy, chosen].into_iter().find(|f| ok != 0 && f.is_file())
}

fn read_colors(file: &Path) -> Option<(Rgb, Rgb)> {
    let picture = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = picture.thumbnail(120, 120).to_rgb8();
    pick_colors(small.pixels().map(|p| p.0))
}

/// Finds the two colors that stand out most, brighter one first.
fn pick_colors(pixels: impl Iterator<Item = Rgb>) -> Option<(Rgb, Rgb)> {
    #[derive(Clone, Copy, Default)]
    struct Group {
        weight: f64,
        sum: [f64; 3],
    }
    // Grouped by hue. Lively colors count for more than gray ones, even where there are fewer of them.
    let mut groups = [Group::default(); 24];
    for rgb in pixels {
        let [h, s, l] = to_hsl(rgb);
        let weight = s * s * (1.0 - (2.0 * l - 1.0).abs()).max(0.0);
        let g = &mut groups[(h / 15.0) as usize % 24];
        g.weight += weight;
        for (sum, c) in g.sum.iter_mut().zip(rgb) {
            *sum += c as f64 * weight;
        }
    }
    let strongest = |allowed: &dyn Fn(usize) -> bool| {
        (0..24).filter(|&i| allowed(i)).max_by(|&a, &b| groups[a].weight.total_cmp(&groups[b].weight))
    };
    let color = |i: usize| lively(groups[i].sum.map(|c| (c / groups[i].weight) as u8));
    let first = strongest(&|_| true).filter(|&i| groups[i].weight > 0.5)?;
    let apart = |i: usize| (i + 24 - first) % 24;
    let second =
        strongest(&|i| matches!(apart(i), 2..=6 | 18..=22)).filter(|&i| groups[i].weight > groups[first].weight * 0.08);
    let a = color(first);
    let b = second.map_or_else(|| companion(a), color);
    Some(if to_hsl(a)[2] >= to_hsl(b)[2] { (a, b) } else { (b, a) })
}

/// The same color with its hue turned by some degrees.
pub fn turn(rgb: Rgb, degrees: f64) -> Rgb {
    let [h, s, l] = to_hsl(rgb);
    from_hsl([(h + degrees).rem_euclid(360.0), s, l])
}

/// Makes a color strong enough to be seen on any background.
fn lively(rgb: Rgb) -> Rgb {
    let [h, s, l] = to_hsl(rgb);
    from_hsl([h, s.max(0.5), l.clamp(0.46, 0.64)])
}

/// A neighboring color to blend into.
fn companion(rgb: Rgb) -> Rgb {
    let [h, s, l] = to_hsl(rgb);
    from_hsl([(h + 38.0) % 360.0, s, (l * 0.96).clamp(0.0, 1.0)])
}

fn to_hsl(rgb: Rgb) -> [f64; 3] {
    let [r, g, b] = rgb.map(|c| c as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, d / (1.0 - (2.0 * l - 1.0).abs()), l]
}

fn from_hsl([h, s, l]: [f64; 3]) -> Rgb {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_way_there_and_back() {
        for rgb in [[20, 184, 166], [59, 130, 246], [255, 0, 0], [128, 128, 128], [250, 240, 10]] {
            assert_eq!(from_hsl(to_hsl(rgb)), rgb);
        }
    }

    #[test]
    fn lively_colors_win_over_gray() {
        let gray = std::iter::repeat_n([120, 120, 124], 5000);
        let orange = std::iter::repeat_n([240, 120, 20], 600);
        let pink = std::iter::repeat_n([190, 40, 120], 400);
        let blue = std::iter::repeat_n([30, 70, 200], 500);
        let (a, b) = pick_colors(gray.chain(orange).chain(pink).chain(blue)).unwrap();
        assert!(a[0] > 200 && a[2] < 90, "{a:?}");
        // Blue is there more often than pink, but too far from orange to blend with it
        assert!(b[0] > 150 && b[2] > 100, "{b:?}");
    }

    #[test]
    fn a_gray_wallpaper_has_no_color() {
        assert_eq!(pick_colors(std::iter::repeat_n([90, 90, 90], 100)), None);
    }
}
