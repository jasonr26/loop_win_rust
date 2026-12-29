//! What the newest release on GitHub says about itself, and what is in its files.

use std::fmt;
use std::io::{Cursor, Read};
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::report::REPOSITORY;
use crate::settings::write_file;

/// The file that describes the newest release that is published, made by `packaging/newest.py`. Drafts don't count.
pub const NEWEST: &str = "https://github.com/jasonr26/loop_win_rust/releases/latest/download/latest.json";

/// GitHub's own answer about that release, for one without the file, such as 0.5.0. It has the same form.
///
/// GitHub gives only 60 answers an hour to one network, so this comes second.
pub const NEWEST_FROM_API: &str = "https://api.github.com/repos/jasonr26/loop_win_rust/releases/latest";

/// What the portable version is made of. The first one is the program.
pub const PORTABLE_FILES: [&str; 4] = ["loopwin.exe", "README.md", "LICENSE", "THIRD-PARTY-LICENSES.txt"];

/// Far more than LoopWin needs, but a limit all the same.
pub const MAX_DOWNLOAD: u64 = 100 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// This program's own version.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("the build checks the version")
    }

    /// Reads three numbers, such as `0.5.0`, and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(|n| n.parse().ok());
        let version = Self(numbers.next()??, numbers.next()??, numbers.next()??);
        (version.to_string() == text).then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How this copy of LoopWin came to the PC, and so how it is replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Setup,
    Portable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub url: String,
    pub size: u64,
    sha256: [u8; 32],
}

impl Download {
    /// Whether these bytes are exactly the file of the release.
    pub fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.size && Sha256::digest(bytes).as_slice() == self.sha256
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// What changed, as plain text.
    pub notes: String,
    setup: Option<Download>,
    portable: Option<Download>,
}

impl Release {
    pub fn from_json(json: &[u8]) -> Option<Self> {
        Self::with_files_at(json, &format!("{REPOSITORY}/releases/download"))
    }

    /// Only the names, sizes and checksums come from the answer. Where the files are is always known.
    pub fn with_files_at(json: &[u8], address: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Answer {
            tag_name: String,
            body: Option<String>,
            assets: Vec<Asset>,
        }
        #[derive(Deserialize)]
        struct Asset {
            name: String,
            size: u64,
            digest: Option<String>,
        }
        let answer: Answer = serde_json::from_slice(json).ok()?;
        let version = Version::parse(answer.tag_name.strip_prefix('v')?)?;
        let download = |ending: &str| {
            let name = format!("LoopWin-{version}-{ending}");
            let asset = answer.assets.iter().find(|a| a.name == name && a.size <= MAX_DOWNLOAD)?;
            let sha256 = from_hex(asset.digest.as_deref()?.strip_prefix("sha256:")?)?;
            Some(Download { url: format!("{address}/v{version}/{name}"), name, size: asset.size, sha256 })
        };
        Some(Self {
            version,
            notes: plain(answer.body.as_deref().unwrap_or_default()),
            setup: download("setup.exe"),
            portable: download("portable.zip"),
        })
    }

    pub fn download(&self, form: Form) -> Option<&Download> {
        match form {
            Form::Setup => self.setup.as_ref(),
            Form::Portable => self.portable.as_ref(),
        }
    }

    pub fn page(&self) -> String {
        format!("{REPOSITORY}/releases/tag/v{}", self.version)
    }
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}

/// The changes in the notes of a release, without the part about downloads and without Markdown.
fn plain(notes: &str) -> String {
    const MOST: usize = 3000;
    let mut out = String::new();
    for line in notes.lines().take_while(|l| l.trim_end() != "## Download") {
        let line = line.replace("**", "").replace('`', "");
        let line = match line.strip_prefix("- ") {
            Some(point) => format!("\u{2022} {point}"),
            None => line.trim_start_matches('#').trim().to_owned(),
        };
        out.push_str(&without_links(&line));
        out.push('\n');
    }
    if let Some((end, _)) = out.char_indices().nth(MOST) {
        out.truncate(end);
        out.push('\u{2026}');
    }
    out.trim().to_owned()
}

/// Leaves only the text of `[text](address)`.
fn without_links(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('[')
        && let Some((text, after)) = after.split_once("](")
        && let Some((_, after)) = after.split_once(')')
    {
        out.push_str(before);
        out.push_str(text);
        rest = after;
    }
    out + rest
}

/// Unpacks the files of the portable version, in the order of [`PORTABLE_FILES`]. All of them have to be there.
pub fn unpack(zip: &[u8]) -> Option<Vec<(&'static str, Vec<u8>)>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).ok()?;
    let mut file = |name| {
        let file = archive.by_name(&format!("LoopWin/{name}")).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_DOWNLOAD).read_to_end(&mut bytes).ok()?;
        (!bytes.is_empty()).then_some((name, bytes))
    };
    PORTABLE_FILES.into_iter().map(&mut file).collect()
}

/// Remembers which version a notification was about, so there is only one for each.
pub fn told_about(path: &Path) -> Option<Version> {
    Version::parse(std::fs::read_to_string(path).ok()?.trim())
}

pub fn remember_told(path: &Path, version: Version) -> std::io::Result<()> {
    write_file(path, &version.to_string())
}
