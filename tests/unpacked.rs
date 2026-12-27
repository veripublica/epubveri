//! `-i <DIR>`: an unpacked book gets the findings its package gets, from the
//! real binary, and a directory that is no book is refused.

use std::path::{Path, PathBuf};
use std::process::Command;

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="E/p.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const OPF: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="i">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier><dc:title>T</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2020-01-01T00:00:00Z</meta></metadata><manifest><item id="n" href="n.xhtml" media-type="application/xhtml+xml" properties="nav"/></manifest><spine><itemref idref="n"/></spine></package>"#;
const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="n.xhtml">C</a></li></ol></nav></body></html>"#;

struct Book(PathBuf);

impl Book {
    fn new(name: &str) -> Book {
        let root = std::env::temp_dir().join(format!("epubveri-dir-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let book = Book(root);
        book.write("mimetype", "application/epub+zip");
        book.write("META-INF/container.xml", CONTAINER);
        book.write("E/p.opf", OPF);
        book.write("E/n.xhtml", NAV);
        book
    }

    fn write(&self, name: &str, body: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.0.join(name)).unwrap();
    }

    /// Exit code, ids and the reason an input was not read.
    fn check(&self) -> (i32, Vec<String>, String) {
        let (code, out) = run(&self.0, &["--format", "json", "-u"]);
        let json: serde_json::Value = serde_json::from_str(&out).unwrap();
        let input = &json["inputs"][0];
        let ids = input["items"].as_array().map_or(Vec::new(), |items| {
            let id = |i: &serde_json::Value| i["code"].as_str().unwrap().to_string();
            items.iter().map(id).collect()
        });
        let error = input["error"].as_str().unwrap_or_default().to_string();
        (code, ids, error)
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(path: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_epubveri"))
        .arg("-i")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
fn a_sound_book_passes_and_the_output_says_what_was_checked() {
    let book = Book::new("sound");
    assert_eq!(book.check(), (0, vec![], String::new()));
    let (code, out) = run(&book.0, &[]);
    assert!(code == 0 && out.contains("An unpacked directory was checked"));
    assert_eq!(run(&book.0, &["--format", "ids"]), (0, String::new()));
    let (_, out) = run(&book.0, &["--accessibility"]);
    assert!(out.contains("A11Y-001"));
}

#[test]
fn faults_of_the_book_are_found() {
    let ids = |name: &str, change: &dyn Fn(&Book)| {
        let book = Book::new(name);
        change(&book);
        let (code, ids, error) = book.check();
        assert_eq!(error, "", "{name}");
        (code, ids.join(" "))
    };
    let is = |code, ids: &str| (code, ids.to_string());
    assert_eq!(
        ids("type", &|b| b.write("mimetype", "application/zip")),
        is(1, "PKG-007")
    );
    assert_eq!(ids("none", &|b| b.remove("mimetype")), is(1, "PKG-006"));
    assert_eq!(
        ids("enc", &|b| b
            .write("META-INF/encryption.xml", "<encryption")),
        is(1, "RSC-005")
    );
    assert_eq!(
        ids("empty", &|b| std::fs::create_dir(b.0.join("fonts"))
            .unwrap()),
        is(0, "PKG-014")
    );
    // The name on disk decides, on a file system that ignores case too.
    let case = ids("case", &|b| {
        std::fs::rename(b.0.join("E/n.xhtml"), b.0.join("E/N.xhtml")).unwrap()
    });
    assert!(case.0 == 1 && case.1.contains("RSC-001"), "{case:?}");
    // A hidden file is the book's own; what git and the Finder leave is not.
    assert_eq!(ids("hidden", &|b| b.write("E/.x", "x")), is(0, "OPF-003"));
    let left = |b: &Book| {
        b.write(".git/objects/a b", "x");
        b.write("E/.DS_Store", "x");
    };
    assert_eq!(ids("left", &left), is(0, ""));
}

#[test]
fn what_is_no_book_is_refused() {
    let book = Book::new("folder");
    book.remove("mimetype");
    book.remove("META-INF/container.xml");
    std::fs::remove_dir(book.0.join("META-INF")).unwrap();
    let (code, ids, error) = book.check();
    assert!(code == 2 && ids.is_empty());
    assert!(
        error.contains("A folder of books is not accepted"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_refused() {
    let book = Book::new("link");
    std::os::unix::fs::symlink("/etc/hosts", book.0.join("E/hosts")).unwrap();
    let (code, _, error) = book.check();
    assert!(code == 2 && error.contains("symbolic link"), "{error}");
}
