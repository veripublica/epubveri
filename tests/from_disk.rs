//! A book given by path stays on disk and is read as the checks ask. It has
//! to say what the same bytes say in memory, for a broken archive above all:
//! the raw scans of the ZIP structure read the two differently.

use std::io::{Cursor, Write};
use std::path::PathBuf;

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        Temp(std::env::temp_dir().join(format!("epubveri-disk-{}-{name}.epub", std::process::id())))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn book(padding: usize, comment: &str) -> Vec<u8> {
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default();
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, body: &[u8], o| {
        z.start_file(name, o).unwrap();
        z.write_all(body).unwrap();
    };
    add("mimetype", b"application/epub+zip", stored);
    add("META-INF/container.xml", br#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="p.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#, deflated);
    add("p.opf", br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="i">x</dc:identifier><dc:title>T</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2026-01-01T00:00:00Z</meta></metadata><manifest><item id="n" href="n.xhtml" media-type="application/xhtml+xml" properties="nav"/></manifest><spine><itemref idref="n"/></spine></package>"#, deflated);
    add("n.xhtml", br#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="n.xhtml">T</a></li></ol></nav></body></html>"#, deflated);
    // Past the 64 KiB at the end that every reader holds.
    add("padding.bin", &vec![7; padding], stored);
    z.set_comment(comment).unwrap();
    z.finish().unwrap().into_inner()
}

fn findings(r: &epubveri::report::Report) -> Vec<String> {
    r.messages.iter().map(|m| format!("{m:?}")).collect()
}

fn same_both_ways(bytes: &[u8], file: &Temp, what: &str) -> Vec<String> {
    std::fs::write(&file.0, bytes).unwrap();
    let disk = findings(&epubveri::validate_path(&file.0).expect(what));
    assert_eq!(
        disk,
        findings(&epubveri::validate_bytes(bytes.to_vec())),
        "{what}"
    );
    disk
}

/// `good` damaged in every way below; `name` keeps the tests' files apart.
fn damaged(name: &str, good: &[u8], every_header: bool) {
    let file = Temp::new(name);
    let mut different = std::collections::HashSet::new();
    different.insert(same_both_ways(good, &file, "whole"));
    let mut prefixed = vec![0; 100];
    prefixed.extend(good);
    different.insert(same_both_ways(&prefixed, &file, "prefixed"));
    for cut in [1, 21, 57, 58, 500, good.len() / 2, good.len() - 1] {
        different.insert(same_both_ways(&good[..cut], &file, "cut"));
    }
    // Each byte of the end record, of the first directory header and of the
    // first local header, set to both extremes.
    let find = |sig: &[u8]| good.windows(4).position(|w| w == sig).unwrap();
    let (end, directory) = (find(b"PK\x05\x06"), find(b"PK\x01\x02"));
    let headers = if every_header {
        directory..directory + 46
    } else {
        0..0
    };
    for at in (end..end + 22).chain(headers).chain(0..38) {
        for value in [0, 255] {
            let mut bad = good.to_vec();
            bad[at] = value;
            different.insert(same_both_ways(&bad, &file, &format!("{at} = {value}")));
        }
    }
    assert!(different.len() > 5, "the damage changed what is reported");
}

#[test]
fn a_small_broken_archive_says_the_same_from_disk() {
    damaged("small", &book(0, ""), true);
}

#[test]
fn a_large_broken_archive_says_the_same_from_disk() {
    damaged("large", &book(70_000, ""), true);
}

#[test]
fn a_long_comment_says_the_same_from_disk() {
    damaged("comment", &book(70_000, &"c".repeat(60_000)), false);
}

#[test]
fn a_directory_and_a_missing_file_are_errors() {
    assert!(epubveri::validate_path(&std::env::temp_dir()).is_err());
    let missing = epubveri::validate_path(&Temp::new("missing").0).unwrap_err();
    assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
}
