//! `--accessibility` adds to the output and changes nothing in it: run the
//! real binary with and without it, on a valid book and on a broken one.

use std::io::Write;
use std::process::{Command, Output};

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="p.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const OPF: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="i">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier><dc:title>T</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2020-01-01T00:00:00Z</meta></metadata><manifest><item id="n" href="n.xhtml" media-type="application/xhtml+xml" properties="nav"/></manifest><spine><itemref idref="n"/></spine></package>"#;
const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="n.xhtml">C</a></li></ol></nav>EXTRA</body></html>"#;

fn book(name: &str, extra: &str) -> std::path::PathBuf {
    let path =
        std::env::temp_dir().join(format!("epubveri-a11y-{}-{name}.epub", std::process::id()));
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", CONTAINER),
        ("p.opf", OPF),
        ("n.xhtml", &NAV.replace("EXTRA", extra)),
    ] {
        z.start_file(name, stored).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    path
}

fn run(path: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_epubveri"))
        .arg("-i")
        .arg(path)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn the_epub_report_and_the_exit_code_stay_the_same() {
    for (name, extra, exit) in [
        ("valid", "", 0),
        ("broken", "<p><img src=\"no.png\"/></p>", 1),
    ] {
        let path = book(name, extra);
        let plain = run(&path, &[]);
        let with = run(&path, &["--accessibility"]);
        assert_eq!(plain.status.code(), Some(exit), "{name}");
        assert_eq!(with.status.code(), Some(exit), "{name}");
        let (plain, with) = (
            String::from_utf8(plain.stdout).unwrap(),
            String::from_utf8(with.stdout).unwrap(),
        );
        assert!(!plain.contains("A11Y-") && !plain.contains("Accessibility"));
        let section = with
            .strip_prefix(&plain)
            .expect("the EPUB report comes first, unchanged");
        assert!(section.starts_with("Accessibility (") && section.contains("A11Y-001"));

        let json = |args: &[&str]| -> serde_json::Value {
            serde_json::from_slice(&run(&path, args).stdout).unwrap()
        };
        let plain = json(&["--format", "json"]);
        let mut with = json(&["--format", "json", "--accessibility"]);
        assert!(plain["inputs"][0].get("accessibility").is_none());
        let a11y = with["inputs"][0]
            .as_object_mut()
            .unwrap()
            .remove("accessibility")
            .expect("the object is there with the option");
        assert_eq!(plain, with, "{name}: nothing else in the envelope moved");
        assert_eq!(a11y["checked"], true);
        assert_eq!(a11y["findings"][0]["level"], "must");
        std::fs::remove_file(&path).unwrap();
    }
}
