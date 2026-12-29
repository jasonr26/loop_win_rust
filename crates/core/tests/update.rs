use std::io::{Cursor, Write};

use loopwin_core::update::{Form, PORTABLE_FILES, Release, Version, remember_told, told_about, unpack};

const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

fn answer(tag: &str, assets: &str) -> Vec<u8> {
    let body = "- **Glide.** Windows glide into `place`, as in [Loop](https://example.com).\\r\\n- More\\r\\n\\r\\n\
                ## Download\\r\\n\\r\\n- **LoopWin-setup.exe** installs it.";
    format!(r#"{{"tag_name": "{tag}", "draft": false, "body": "{body}", "assets": [{assets}]}}"#).into_bytes()
}

fn asset(name: &str, digest: &str) -> String {
    format!(r#"{{"name": "{name}", "size": 5, "digest": "{digest}", "browser_download_url": "https://example.com/x"}}"#)
}

#[test]
fn versions_are_compared_by_number() {
    let v = |text| Version::parse(text).unwrap();
    assert!(v("0.10.0") > v("0.9.9"));
    assert!(v("1.0.0") > v("0.99.99"));
    assert_eq!(v("0.5.0"), v("0.5.0"));
    assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    for wrong in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.2.3-beta", "01.2.3", "+1.2.3", " 1.2.3"] {
        assert_eq!(Version::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn reads_a_release() {
    let digest = format!("sha256:{HELLO}");
    let assets = [asset("LoopWin-0.6.0-setup.exe", &digest), asset("LoopWin-0.6.0-portable.zip", &digest)].join(", ");
    let release = Release::from_json(&answer("v0.6.0", &assets)).unwrap();
    assert_eq!(release.version, Version::parse("0.6.0").unwrap());
    assert_eq!(release.notes, "\u{2022} Glide. Windows glide into place, as in Loop.\n\u{2022} More");
    assert_eq!(release.page(), "https://github.com/jasonr26/loop_win_rust/releases/tag/v0.6.0");
    let setup = release.download(Form::Setup).unwrap();
    // Never the address from the answer
    let address = "https://github.com/jasonr26/loop_win_rust/releases/download/v0.6.0/LoopWin-0.6.0-setup.exe";
    assert_eq!(setup.url, address);
    assert!(setup.matches(b"hello"));
    assert!(!setup.matches(b"hellp"));
    assert!(!setup.matches(b"hello "));
    assert!(release.download(Form::Portable).unwrap().url.ends_with("/v0.6.0/LoopWin-0.6.0-portable.zip"));
}

#[test]
fn never_offers_a_file_that_cannot_be_checked() {
    let without = r#"{"name": "LoopWin-0.6.0-setup.exe", "size": 5, "digest": null}"#;
    let short = asset("LoopWin-0.6.0-setup.exe", "sha256:2cf2");
    let other = asset("LoopWin-0.5.0-setup.exe", &format!("sha256:{HELLO}"));
    let odd = asset("LoopWin-0.6.0-setup.exe", &format!("sha256:{}ä", &HELLO[2..]));
    for assets in ["", without, &short, &other, &odd] {
        let release = Release::from_json(&answer("v0.6.0", assets)).unwrap();
        assert_eq!(release.download(Form::Setup), None, "{assets}");
    }
}

#[test]
fn ignores_answers_that_make_no_sense() {
    assert_eq!(Release::from_json(b"<html>"), None);
    assert_eq!(Release::from_json(br#"{"message": "API rate limit exceeded"}"#), None);
    for tag in ["0.6.0", "v0.6", "nightly", "v0.6.0/../../other"] {
        assert_eq!(Release::from_json(&answer(tag, "")), None, "{tag}");
    }
}

fn zipped(names: &[&str]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for name in names {
        zip.start_file(format!("LoopWin/{name}"), options).unwrap();
        zip.write_all(name.repeat(100).as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn unpacks_the_portable_version() {
    let files = unpack(&zipped(&["extra.txt", "LICENSE", "README.md", "THIRD-PARTY-LICENSES.txt", "loopwin.exe"]));
    let files = files.unwrap();
    assert_eq!(files.iter().map(|f| f.0).collect::<Vec<_>>(), PORTABLE_FILES);
    assert!(files.iter().all(|(name, bytes)| *bytes == name.repeat(100).as_bytes()));
}

#[test]
fn an_incomplete_archive_is_not_used() {
    assert!(unpack(&zipped(&["loopwin.exe", "README.md"])).is_none());
    assert!(unpack(b"not a zip").is_none());
    let whole = zipped(&PORTABLE_FILES);
    assert!(unpack(&whole[..whole.len() / 2]).is_none());
}

#[test]
fn tells_about_each_version_once() {
    let path = std::env::temp_dir().join(format!("loopwin-told-{}", std::process::id())).join("told.txt");
    assert_eq!(told_about(&path), None);
    let version = Version::parse("0.6.0").unwrap();
    remember_told(&path, version).unwrap();
    assert_eq!(told_about(&path), Some(version));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
