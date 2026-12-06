use chrono::NaiveDate;
use cronista::controller::is_network_path;
use cronista::downloads::{verify, RemoteFile};
use cronista::engine::transcript::TranscriptionSegment;
use cronista::export::write_word;
use std::fs;
use std::io::Read;
use std::path::Path;
use tempfile::TempDir;

// F2: Word exports must not contain characters that XML 1.0 forbids.

#[test]
fn word_export_drops_xml_illegal_characters() {
    let dir = TempDir::new().unwrap();
    let dt = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap().and_hms_opt(10, 0, 0).unwrap();
    let segs = vec![TranscriptionSegment::new(0.0, 2.0, "a\u{1}b\u{8}c\u{b}d\u{1f}e\u{fffe}f\tg", None)];
    let path = write_word(&segs, &dir.path().join("t.docx"), "Ti\u{2}tle\u{ffff}", dt, Some("en"), None, false).unwrap();

    let mut archive = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
    let mut xml = String::new();
    archive.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();

    let illegal = xml
        .chars()
        .find(|&c| (c < '\u{20}' && !matches!(c, '\t' | '\n' | '\r')) || c == '\u{fffe}' || c == '\u{ffff}');
    assert_eq!(illegal, None);
    assert!(xml.contains("abcdef\tg"));
    assert!(xml.contains("Title"));
}

// F4: network paths are refused before the file system is touched.

#[test]
fn unc_and_device_paths_are_network_paths() {
    for raw in [
        r"\\203.0.113.1\share\clip.mp4",
        r"//203.0.113.1/share/clip.mp4",
        r"\\?\UNC\203.0.113.1\share\clip.mp4",
        r"\\.\pipe\clip.mp4",
        r"\\?\GLOBALROOT\Device\clip.mp4",
    ] {
        assert!(is_network_path(Path::new(raw)), "{raw}");
    }
}

#[test]
fn local_drive_paths_are_not_network_paths() {
    for raw in [r"C:\Videos\clip.mp4", r"\\?\C:\Videos\clip.mp4", r"D:/clip.mp4", "clip.mp4"] {
        assert!(!is_network_path(Path::new(raw)), "{raw}");
    }
}

// F3: model files are hash-checked before they are loaded.

const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

fn hello_file() -> RemoteFile {
    RemoteFile::new("model.onnx", "https://example.invalid/model.onnx", 5, HELLO_SHA256)
}

#[test]
fn verify_accepts_files_matching_their_pinned_hash() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("model.onnx"), b"hello").unwrap();
    assert_eq!(verify(dir.path(), &[hello_file()]), Ok(()));
}

#[test]
fn verify_rejects_and_removes_a_same_size_swapped_file() {
    let dir = TempDir::new().unwrap();
    let swapped = dir.path().join("model.onnx");
    fs::write(&swapped, b"HELLO").unwrap();

    let err = verify(dir.path(), &[hello_file()]).unwrap_err();

    assert!(err.contains("model.onnx"), "{err}");
    assert!(!swapped.exists(), "a file that fails the check must not stay on disk");
}

#[test]
fn verify_rejects_a_missing_file() {
    let dir = TempDir::new().unwrap();
    assert!(verify(dir.path(), &[hello_file()]).is_err());
}
