//! The files Pliego opens are the files its installers say it opens: the Linux MIME package, the
//! macOS document types and the Windows registrations name the formats Pliego reads, and each of
//! them really opens. `.indd` and `.indt` are InDesign files Pliego converts as far as it can;
//! here they are checked to be routed to that converter and refused cleanly when damaged.

use std::path::Path;

use pliego_engine::Session;
use serde_json::json;

/// Pliego's own format, with the older names that still open, and IDML.
const NATIVE: &[&str] = &["pli", "pliego", "designcraft"];
const INTERCHANGE: &[&str] = &["idml", "indd", "indt"];

fn packaging(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging").join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

#[test]
fn every_installer_names_the_formats_it_associates() {
    let mime = packaging("linux/dev.danielmiguelt.Pliego.mime.xml");
    let plist = packaging("macos/Info.plist.in");
    let wix = packaging("windows/pliego.wxs");
    for ext in NATIVE.iter().chain(&INTERCHANGE[..1]) {
        assert!(mime.contains(&format!("pattern=\"*.{ext}\"")), "mime.xml: .{ext}");
        assert!(plist.contains(&format!("<string>{ext}</string>")), "Info.plist.in: .{ext}");
    }
    // The InDesign formats are declared for macOS only (a Viewer, never the default).
    for ext in &INTERCHANGE[1..] {
        assert!(plist.contains(&format!("<string>{ext}</string>")), "Info.plist.in: .{ext}");
    }
    // Windows registers the current name and IDML; the older name is read but not advertised.
    assert!(wix.contains("Extension Id=\"pli\""), "pliego.wxs: .pli");
    assert!(wix.contains("Extension Id=\"pliego\""), "pliego.wxs: .pliego");
    assert!(wix.contains("Software\\Classes\\.idml\\OpenWithProgids"), "pliego.wxs: .idml");
}

#[test]
fn the_desktop_entry_lists_every_declared_mime_type() {
    let mime = packaging("linux/dev.danielmiguelt.Pliego.mime.xml");
    let desktop = packaging("linux/dev.danielmiguelt.Pliego.desktop");
    let line = desktop.lines().find_map(|l| l.strip_prefix("MimeType=")).expect("MimeType=");
    for part in mime.split("<mime-type type=\"").skip(1) {
        let name = part.split('"').next().unwrap_or_default();
        assert!(line.split(';').any(|m| m == name), "{name}");
    }
}

#[test]
fn every_native_extension_opens_the_saved_document_in_any_case() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new();
    s.execute("file.newSample", &json!({})).unwrap();
    let saved = dir.path().join("source.pli");
    s.execute("file.saveAs", &json!({"path": saved})).unwrap();
    let pages = s.doc().unwrap().doc.page_count();
    assert!(pages > 0);
    for ext in NATIVE {
        for name in [format!("book.{ext}"), format!("BOOK.{}", ext.to_uppercase())] {
            let copy = dir.path().join(&name);
            std::fs::copy(&saved, &copy).unwrap();
            let mut again = Session::new();
            again.execute("file.open", &json!({"path": copy})).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(again.doc().unwrap().doc.page_count(), pages, "{name}");
        }
    }
}

#[test]
fn idml_written_by_pliego_opens_again_with_its_pages() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new();
    s.execute("file.newSample", &json!({})).unwrap();
    let pages = s.doc().unwrap().doc.page_count();
    let path = dir.path().join("mag.idml");
    s.execute("file.exportIdml", &json!({"path": path})).unwrap();
    let mut again = Session::new();
    again.execute("file.open", &json!({"path": path})).unwrap();
    assert_eq!(again.doc().unwrap().doc.page_count(), pages);
}

#[test]
fn a_damaged_file_of_any_associated_extension_is_refused_without_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    for ext in NATIVE.iter().chain(INTERCHANGE) {
        let path = dir.path().join(format!("broken.{ext}"));
        std::fs::write(&path, b"not a layout at all").unwrap();
        let mut s = Session::new();
        assert!(s.execute("file.open", &json!({"path": path})).is_err(), ".{ext}");
    }
}
