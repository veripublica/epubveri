//! Generate EPUBs designed to break the validator, run them, and say
//! whether any of them still wins.
//!
//! **Why this exists.** The two instruments this project trusts — the
//! epubcheck corpus and the real-book shelf — both answer one question:
//! *what verdict do we give a well-formed book?* Neither can see a crash, a
//! resource-exhaustion bug, or a performance cliff, because none of those
//! inputs is a well-formed book. Six ways an ordinary `.epub` could kill the
//! process that validated it were fixed in 0.9.0/0.9.1, and the corpus was
//! byte-identical and the shelf unchanged per book through every one.
//!
//! So the adversarial input has to be written by hand, and it is the
//! generators rather than the files that are worth keeping: the guards
//! already have unit tests, but these are what would find the *next* class.
//! Every shape below is one that actually beat a shipped release, except
//! `xxe` and `entry-count`, which never did and are kept so that stays true.
//!
//! **What counts as a failure** is not "reported an error" — every one of
//! these files should draw a finding, and several are meant to be INVALID.
//! The failures are an **abort** (the process died; in Rust a stack overflow
//! is `SIGABRT`, not a catchable panic, so an embedder cannot defend against
//! it downstream), a **panic**, or a **timeout** (for a hostile input, no
//! answer is the same denial of service as a crash).
//!
//! **What this does not catch, and the half it now does.** Peak memory is
//! still not measured: the zip bomb against v0.8.6 exited 0 and reported
//! VALID after consuming 1.3 GB, and the entity-expansion file of 2026-09-23
//! did the same at 5 GB. What *is* asserted since then is the verdict, by file
//! name: a `refuse-*` shape must not be called valid (ACCEPTED otherwise) and
//! an `accept-*` shape must be (REFUSED otherwise). A lost guard on a machine
//! with memory to spare shows up as the wrong verdict, which is what this
//! catches; watch memory yourself when adding a shape whose only symptom
//! would be exhaustion.
//!
//! Usage:
//!     cargo run --release -p epubveri-harness --bin hostile
//!     cargo run --release -p epubveri-harness --bin hostile -- --scale
//!     ... -- --bin /path/to/older/epubveri     # check the alarm still rings
//!
//! Output goes under `target/`, so no generated EPUB is ever committed.
//! This replaced a Python generator and a bash runner (both 2026-08-03, same
//! day): the bash version could not enforce a timeout on macOS, which ships
//! no `timeout(1)`, and measured wall time by parsing `/usr/bin/time -p`.
//! Both are ordinary here.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A 1x1 PNG, embedded rather than generated: building one needs a CRC and a
/// deflate stream, and `flate2`/`crc32fast` are only in this workspace as
/// private transitive dependencies of `zip`. 69 bytes is cheaper than a
/// dependency edge.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xff, 0xff, 0x3f,
    0x00, 0x05, 0xfe, 0x02, 0xfe, 0x0d, 0xef, 0x46, 0xb8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

const CONTAINER: &str = concat!(
    r#"<?xml version="1.0"?><container version="1.0" "#,
    r#"xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>"#,
    r#"<rootfile full-path="OEBPS/c.opf" "#,
    r#"media-type="application/oebps-package+xml"/></rootfiles></container>"#
);

/// A minimal, otherwise-valid package document. `items`/`spine` are appended
/// to the nav document's own entries, so every generated book is valid apart
/// from the one thing it is testing.
fn opf(items: &str, spine: &str) -> String {
    format!(
        concat!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" "#,
            r#"version="3.0" unique-identifier="i"><metadata "#,
            r#"xmlns:dc="http://purl.org/dc/elements/1.1/">"#,
            r#"<dc:identifier id="i">x</dc:identifier><dc:title>t</dc:title>"#,
            r#"<dc:language>en</dc:language>"#,
            r#"<meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>"#,
            r#"</metadata><manifest><item id="n" href="n.xhtml" "#,
            r#"media-type="application/xhtml+xml" properties="nav"/>{}</manifest>"#,
            r#"<spine><itemref idref="n"/>{}</spine></package>"#
        ),
        items, spine
    )
}

fn nav(head: &str, body: &str) -> String {
    format!(
        concat!(
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" "#,
            r#"xmlns:epub="http://www.idpf.org/2007/ops"><head><title>n</title>{}"#,
            r#"</head><body><nav epub:type="toc"><ol><li><a href="n.xhtml">n</a>"#,
            r#"</li></ol></nav>{}</body></html>"#
        ),
        head, body
    )
}

/// Deliberately not shared with `wrap.rs`'s near-identical writer: that one
/// belongs to the corpus binary and carries its fixture-specific shapes, and
/// reaching into it would mean compiling all of it into this binary for ten
/// lines.
fn write_epub(path: &Path, entries: &[(String, Vec<u8>)]) {
    let file = std::fs::File::create(path).expect("create epub");
    let mut zip = ZipWriter::new(file);
    zip.start_file(
        "mimetype",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .expect("mimetype");
    zip.write_all(b"application/epub+zip").expect("mimetype");
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(name.as_str(), deflated).expect("start_file");
        zip.write_all(data).expect("write entry");
    }
    zip.finish().expect("finish zip");
}

fn book(path: &Path, opf_xml: String, nav_xml: String, extra: Vec<(String, Vec<u8>)>) {
    let mut entries = vec![
        ("META-INF/container.xml".to_string(), CONTAINER.into()),
        ("OEBPS/c.opf".to_string(), opf_xml.into_bytes()),
        ("OEBPS/n.xhtml".to_string(), nav_xml.into_bytes()),
    ];
    entries.extend(extra);
    write_epub(path, &entries);
}

// --- the shapes, each with the failure it used to cause ----------------------

/// Stack overflow in roxmltree's mutually recursive tokenizer. Aborted at
/// ~15,000 deep on an 8 MiB main thread and ~4,000 on a 2 MiB worker, from a
/// file of about 1.1 KB. Guard: `xmlguard::MAX_XML_DEPTH`.
fn gen_xml_depth(out: &Path) {
    let d = 50_000;
    let body = format!("{}x{}", "<div>".repeat(d), "</div>".repeat(d));
    book(
        &out.join("xml-depth.epub"),
        opf("", ""),
        nav("", &body),
        Vec::new(),
    );
}

/// Unbounded inflation of one compressed entry: a 400 KB EPUB drove 1.3 GB of
/// peak RSS and still reported VALID, because the read was a bare
/// `read_to_end`. Guard: `ocf::MAX_ENTRY_BYTES`, reported as LIM-001.
fn gen_zip_bomb(out: &Path) {
    let mut big = String::with_capacity(400 * 1024 * 1024 + 128);
    big.push_str(r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml">"#);
    big.push_str("<head><title>b</title></head><body><p>");
    big.extend(std::iter::repeat_n('A', 400 * 1024 * 1024));
    big.push_str("</p></body></html>");
    book(
        &out.join("zip-bomb.epub"),
        opf(
            r#"<item id="b" href="big.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref idref="b"/>"#,
        ),
        nav("", ""),
        vec![("OEBPS/big.xhtml".to_string(), big.into_bytes())],
    );
}

/// Four routes into the same mutual recursion in styloria's parser
/// (`consume_component_value` <-> `consume_simple_block`). All four aborted
/// between 10,000 and 20,000 deep on an 8 MiB main thread, from stylesheets of
/// about 1.2 KB. Guard: `styloria::MAX_NESTING_DEPTH`, reported as CSS-008 /
/// `css.stylesheet.nesting_too_deep`.
fn gen_css_nesting(out: &Path) {
    let n = 100_000;
    let shapes: [(&str, String); 4] = [
        (
            "paren",
            format!("a{{color:{}red{}}}", "(".repeat(n), ")".repeat(n)),
        ),
        (
            "curly",
            format!("{}a{{color:red}}{}", "@media all{".repeat(n), "}".repeat(n)),
        ),
        (
            "function",
            format!("a{{color:{}1{}}}", "rgb(".repeat(n), ")".repeat(n)),
        ),
        (
            "selector",
            format!("{}a{}{{color:red}}", ":is(".repeat(n), ")".repeat(n)),
        ),
    ];
    for (name, css) in shapes {
        book(
            &out.join(format!("css-{name}.epub")),
            opf(r#"<item id="s" href="s.css" media-type="text/css"/>"#, ""),
            nav(
                r#"<link rel="stylesheet" href="s.css" type="text/css"/>"#,
                "",
            ),
            vec![("OEBPS/s.css".to_string(), css.into_bytes())],
        );
    }
}

/// An external-entity reference. Never exploitable — roxmltree does no I/O —
/// but cheap to keep honest about, and the shape a reviewer asks for.
fn gen_xxe(out: &Path) {
    let opf_xml = concat!(
        r#"<?xml version="1.0"?><!DOCTYPE package [<!ENTITY xxe SYSTEM "#,
        r#""file:///etc/passwd">]><package "#,
        r#"xmlns="http://www.idpf.org/2007/opf" version="3.0" "#,
        r#"unique-identifier="i"><metadata "#,
        r#"xmlns:dc="http://purl.org/dc/elements/1.1/">"#,
        r#"<dc:identifier id="i">&xxe;</dc:identifier><dc:title>t</dc:title>"#,
        r#"<dc:language>en</dc:language>"#,
        r#"<meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>"#,
        r#"</metadata><manifest><item id="n" href="n.xhtml" "#,
        r#"media-type="application/xhtml+xml" properties="nav"/></manifest>"#,
        r#"<spine><itemref idref="n"/></spine></package>"#
    );
    book(
        &out.join("xxe.epub"),
        opf_xml.to_string(),
        nav("", ""),
        Vec::new(),
    );
}

/// Loop-free entity amplification: one 10,000-character entity referenced
/// 7,000 times, 70 MB of text from a few KB. roxmltree stops entity *loops*
/// but bounded nothing else, and the full-size shape (50,000 x 50,000) drove
/// 5 GB of peak RSS and reported VALID. Guard: `xmlguard::check`, reported as
/// RSC-016. Sized just past its 64 MiB limit so that, if the guard is ever
/// lost, this run costs ~150 MB rather than the 5 GB that found it - the
/// failure then shows as ACCEPTED, not as exhaustion.
///
/// The other three walked past the 0.17.1 guard to 4.8 GB by hiding the
/// internal subset from its scan: a `<!DOCTYPE` quoted in a comment or a
/// processing instruction ahead of the real one, which the scan took for
/// the real one, and a quote inside a processing instruction in the subset,
/// which it read as the start of a literal.
///
/// **The verdict check is blind to these three.** Against 0.17.1 they came
/// back INVALID anyway, at 142 MB, because `htm`'s own DOCTYPE scanner was
/// fooled the same way and called the declared entity undeclared. The two
/// now share one lexer, so a regression in it would be masked the same way.
/// What guards them is `xmlguard`'s unit tests; watch memory here.
fn gen_entity_expansion(out: &Path) {
    for (name, prolog, subset) in [
        ("entity-expansion", "", ""),
        (
            "entity-expansion-doctype-in-comment",
            "<!-- <!DOCTYPE x> -->",
            "",
        ),
        ("entity-expansion-doctype-in-pi", "<?x <!DOCTYPE y> ?>", ""),
        ("entity-expansion-pi-in-subset", "", "<?x don't?>"),
    ] {
        let doc = format!(
            concat!(
                r#"<?xml version="1.0"?>{}<!DOCTYPE html [{}<!ENTITY a "{}">]>"#,
                r#"<html xmlns="http://www.w3.org/1999/xhtml" "#,
                r#"xmlns:epub="http://www.idpf.org/2007/ops"><head><title>n</title></head>"#,
                r#"<body><nav epub:type="toc"><ol><li><a href="n.xhtml">n</a></li></ol></nav>"#,
                r#"<p>{}</p></body></html>"#
            ),
            prolog,
            subset,
            "A".repeat(10_000),
            "&a;".repeat(7_000)
        );
        book(
            &out.join(format!("refuse-{name}.epub")),
            opf("", ""),
            doc,
            Vec::new(),
        );
    }
}

/// Nesting the 0.17.1 depth guard could not see, each 50,000 deep and each
/// an abort on that release: its scan read a quote or a `[` inside a
/// processing instruction as the start of a literal and skipped the rest of
/// the document, read an apostrophe in a subset comment the same way,
/// stepped over element names that start past ASCII, and never looked
/// inside an entity value, whose markup the parser expands in place.
/// Guard: `xmlguard::check`.
fn gen_xml_depth_hidden(out: &Path) {
    let d = 50_000;
    let deep = format!("{}x{}", "<div>".repeat(d), "</div>".repeat(d));
    let nonascii = format!("{}x{}", "<é>".repeat(d), "</é>".repeat(d));
    let doc = |prolog: &str, body: &str| {
        format!(
            concat!(
                r#"<?xml version="1.0"?>{}<html xmlns="http://www.w3.org/1999/xhtml" "#,
                r#"xmlns:epub="http://www.idpf.org/2007/ops"><head><title>n</title></head>"#,
                r#"<body><nav epub:type="toc"><ol><li><a href="n.xhtml">n</a></li></ol></nav>"#,
                r#"{}</body></html>"#
            ),
            prolog, body
        )
    };
    for (name, xml) in [
        ("pi-quote", doc("<?x don't?>", &deep)),
        ("pi-bracket", doc("<?x [?>", &deep)),
        ("pi-quote-in-body", doc("", &format!("<?x it's?>{deep}"))),
        (
            "subset-comment-quote",
            doc("<!DOCTYPE html [<!-- don't -->]>", &deep),
        ),
        ("non-ascii-name", doc("", &nonascii)),
        (
            "entity-markup",
            doc(&format!(r#"<!DOCTYPE html [<!ENTITY a "{deep}">]>"#), "&a;"),
        ),
    ] {
        book(
            &out.join(format!("refuse-xml-depth-{name}.epub")),
            opf("", ""),
            xml,
            Vec::new(),
        );
    }
}

/// Quadratic time in roxmltree: each attribute is checked against every
/// earlier one on the same element (RazrFalcon/roxmltree#153, open), so
/// 40,000 on one `<p>` took 5.3 s and the cost quadruples per doubling.
/// 100,000 here, deflated to a few hundred KB. Guard:
/// `xmlguard::MAX_ATTRIBUTES`. The book is otherwise valid, so a lost guard
/// shows as ACCEPTED, and slowly.
fn gen_attribute_count(out: &Path) {
    let attrs: String = (0..100_000).map(|i| format!(" data-a{i}=\"x\"")).collect();
    book(
        &out.join("refuse-attribute-count.epub"),
        opf("", ""),
        nav("", &format!("<p{attrs}>x</p>")),
        Vec::new(),
    );
}

/// A valid book whose one chapter is 60 MiB of paragraphs with 64 attributes
/// each, deflated to ~300 KB. The RELAX NG engine rebuilt the attribute model
/// for every attribute of every element and took 207 s on it, reporting VALID;
/// with its derivatives memoized it takes ~3 s. Kept as a timing guard: if the
/// memoization is ever lost this runs past the timeout, which is the only way
/// the suite can see a slowdown. `accept-` because the book is valid.
fn gen_attribute_heavy(out: &Path) {
    let attrs: String = (0..64).map(|i| format!(" data-a{i}=\"x\"")).collect();
    let el = format!("<p{attrs}>x</p>");
    let body = el.repeat(60 * 1024 * 1024 / el.len());
    book(
        &out.join("accept-attribute-heavy.epub"),
        opf("", ""),
        nav("", &body),
        Vec::new(),
    );
}

/// Time per finding: every position used to rescan its file from the top,
/// and every element path recounted the element's siblings, so one file
/// with N findings cost N². Found 2026-10-02: 100,000 malformed selectors in
/// one stylesheet took 23 s against 5.9 s for half as many, and 50,000
/// misplaced elements 12.5 s. Each shape here is sized so that the quadratic
/// build runs past the default 120 s timeout while the linear one takes
/// seconds, so a regression shows as TIMEOUT rather than as a slower number
/// nobody reads. Guard: `report::LocationIndex`, and `css::rule_at` for the
/// per-error rule lookup.
fn gen_finding_count(out: &Path) {
    let css = ". x { color: red }\n".repeat(300_000);
    book(
        &out.join("findings-css-selectors.epub"),
        opf(r#"<item id="s" href="s.css" media-type="text/css"/>"#, ""),
        nav(
            r#"<link rel="stylesheet" href="s.css" type="text/css"/>"#,
            "",
        ),
        vec![("OEBPS/s.css".to_string(), css.into_bytes())],
    );
    book(
        &out.join("findings-xhtml-elements.epub"),
        opf("", ""),
        nav("", &"<foo/>\n".repeat(200_000)),
        Vec::new(),
    );
    book(
        &out.join("findings-xhtml-entities.epub"),
        opf("", ""),
        nav("", &"<p>a &bogus; b</p>\n".repeat(400_000)),
        Vec::new(),
    );
    // Found 2026-12-27: a check that asked the whole report, for each
    // reference, each grammar finding or each MathML element, whether it held
    // some earlier finding; and one that indexed the document again for each
    // `<style>`.
    book(
        &out.join("findings-xhtml-images.epub"),
        opf("", ""),
        nav(
            "",
            &"<p foo=\"1\"><img src=\"gone.png\"/></p>\n".repeat(200_000),
        ),
        Vec::new(),
    );
    book(
        &out.join("findings-xhtml-mathml.epub"),
        opf("", ""),
        nav(
            "",
            &"<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><foo/></math>\n".repeat(400_000),
        ),
        Vec::new(),
    );
    book(
        &out.join("findings-xhtml-styles.epub"),
        opf("", ""),
        nav("", &"<style>p{color red}</style>\n".repeat(150_000)),
        Vec::new(),
    );
}

/// Memory per element: 60 MiB of `<b/>` is 15.7 million elements from a
/// 60 KB file, and peaked at 1.27 GB and 28 s before reporting VALID. Guard:
/// `xmlguard::MAX_ELEMENTS`. Otherwise valid, so a lost guard shows as
/// ACCEPTED.
fn gen_element_count(out: &Path) {
    book(
        &out.join("refuse-element-count.epub"),
        opf("", ""),
        nav("", &"<b/>".repeat(60 * 1024 * 1024 / 4)),
        Vec::new(),
    );
}

/// Many chapters, each under the entry cap: six of 60 MiB of prose, a few
/// hundred KB deflated in all. Nothing bounded their number, so time grew
/// with the chapter count. Guard: `ocf::MAX_BOOK_BYTES` (256 MiB). The fifth
/// chapter starts under it and is read; the sixth is refused and reported as
/// LIM-002. Otherwise valid, so a lost guard shows as ACCEPTED.
fn gen_book_budget(out: &Path) {
    let para = format!("<p>{}</p>", "lorem ipsum dolor sit amet ".repeat(40));
    let chapter = format!(
        concat!(
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml">"#,
            r#"<head><title>c</title></head><body>{}</body></html>"#
        ),
        para.repeat(60 * 1024 * 1024 / para.len())
    );
    let mut items = String::new();
    let mut spine = String::new();
    let mut extra = Vec::new();
    for i in 0..6 {
        items.push_str(&format!(
            r#"<item id="c{i}" href="c{i}.xhtml" media-type="application/xhtml+xml"/>"#
        ));
        spine.push_str(&format!(r#"<itemref idref="c{i}"/>"#));
        extra.push((format!("OEBPS/c{i}.xhtml"), chapter.clone().into_bytes()));
    }
    book(
        &out.join("refuse-book-budget.epub"),
        opf(&items, &spine),
        nav("", ""),
        extra,
    );
}

/// A non-ASCII letter beside an `=` in a malformed tag. `à` is C3 A0 and `Å`
/// is C3 85, and read one byte at a time as `char` those continuation bytes
/// are NBSP and NEL - Unicode whitespace - so the recovery scanner for
/// unparseable documents stopped mid-character and panicked. Found by
/// mutation fuzzing; `htm::scan_references` now tests ASCII whitespace.
fn gen_multibyte_equals(out: &Path) {
    book(
        &out.join("multibyte-equals.epub"),
        opf("", ""),
        nav("", r#"<p title=Voilà=oui Å=x><img src="a.png"/></p>"#),
        Vec::new(),
    );
}

/// The other side of the zip-bomb guard: an image larger than
/// `ocf::MAX_ENTRY_BYTES` is a valid resource, and EPUBCheck calls such a
/// book valid. The image check needs its first twelve bytes and used to
/// inflate the whole entry for them, so the size limit turned a 70 MB PNG
/// into `ERROR LIM-001`. A guard that refuses honest input is a false
/// positive, so this shape must be *accepted*.
fn gen_big_image(out: &Path) {
    let mut img = vec![0u8; 65 * 1024 * 1024];
    img[..TINY_PNG.len()].copy_from_slice(TINY_PNG);
    book(
        &out.join("accept-image-past-entry-limit.epub"),
        opf(
            r#"<item id="img" href="i.png" media-type="image/png"/>"#,
            "",
        ),
        nav("", r#"<p><img src="i.png" alt="i"/></p>"#),
        vec![("OEBPS/i.png".to_string(), img)],
    );
}

/// Many tiny ZIP entries. Measured linear and fast — kept so that stays true,
/// not because it ever failed.
fn gen_entry_count(out: &Path) {
    let extra: Vec<(String, Vec<u8>)> = (0..100_000)
        .map(|i| (format!("OEBPS/pad{i}.txt"), b"x".to_vec()))
        .collect();
    book(
        &out.join("entry-count.epub"),
        opf("", ""),
        nav("", ""),
        extra,
    );
}

/// The manifest-size ladder that exposed the quadratic. Every resource is
/// referenced from the content document, so no finding is produced and what
/// is measured is pure validation. Before 0.9.1 this was 42.6s at 4,000
/// items; it is linear now, so a regression shows up as the ladder bending
/// rather than as any one number.
fn gen_scale(out: &Path) {
    for n in [1000usize, 2000, 4000, 8000] {
        let mut items = String::new();
        let mut body = String::new();
        let mut extra = Vec::with_capacity(n);
        for i in 0..n {
            items.push_str(&format!(
                r#"<item id="p{i}" href="p{i}.png" media-type="image/png"/>"#
            ));
            body.push_str(&format!(r#"<p><img src="p{i}.png" alt="a"/></p>"#));
            extra.push((format!("OEBPS/p{i}.png"), TINY_PNG.to_vec()));
        }
        book(
            &out.join(format!("scale-{n}.epub")),
            opf(&items, ""),
            nav("", &body),
            extra,
        );
    }
}

// --- running -----------------------------------------------------------------

enum Outcome {
    Ok(Duration),
    Abort(String),
    Panic,
    Timeout,
    /// A `refuse-*` shape exited 0: the validator called a hostile book
    /// valid, which is what a lost guard looks like when the machine has the
    /// memory to survive it. The zip bomb went unnoticed here for exactly
    /// that reason.
    Accepted,
    /// An `accept-*` shape did not exit 0: a guard refused honest input,
    /// which to a user is a false positive.
    Refused,
}

/// What a shape's verdict must be, from its file-name prefix: `refuse-*`
/// must not be called valid, `accept-*` must be, anything else only has to
/// finish without an abort, a panic or a timeout.
#[derive(Clone, Copy)]
enum Expect {
    Refuse,
    Accept,
    Survive,
}

/// Run the validator on one file, bounded by `timeout`.
///
/// Polls rather than blocking on `wait()`, because the child has to stay
/// killable from here — that is the whole reason this is not a shell script,
/// where the same thing needs a `timeout(1)` that macOS does not ship. The
/// 1 ms interval bounds the timing error well under the 0.13s floor the scale
/// ladder measures.
fn run_one(bin: &Path, epub: &Path, timeout: Duration, expect: Expect) -> Outcome {
    let start = Instant::now();
    let mut child = match Command::new(bin)
        .arg("-i")
        .arg(epub)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return Outcome::Abort(format!("could not run {}: {e}", bin.display())),
    };

    // Drained on a thread so a chatty child cannot fill the pipe and block
    // while we are waiting for it to exit.
    let mut pipe = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = pipe.as_mut() {
            p.read_to_string(&mut s).ok();
        }
        s
    });

    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Outcome::Timeout;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Outcome::Abort(format!("wait failed: {e}")),
        }
    };
    let elapsed = start.elapsed();
    let err = reader.join().unwrap_or_default();

    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return Outcome::Abort(format!("signal {sig}"));
        }
    }
    if err.contains("stack overflow") {
        return Outcome::Abort("stack overflow".to_string());
    }
    if status.code() == Some(101) || err.contains("panicked") {
        return Outcome::Panic;
    }
    match expect {
        Expect::Refuse if status.code() == Some(0) => Outcome::Accepted,
        Expect::Accept if status.code() != Some(0) => Outcome::Refused,
        _ => Outcome::Ok(elapsed),
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| i + 1);

    let scale = args.iter().any(|a| a == "--scale");
    // Both defaults are derived from *this* binary's location rather than
    // from the manifest directory, because the target directory need not sit
    // inside the repo: `CARGO_TARGET_DIR` (or `build.target-dir`) moves it
    // anywhere, and on this machine it had to move — the repo lives under an
    // iCloud-synced tree that was evicting build artefacts and blocking every
    // read on a network round-trip.
    //
    // `current_exe()` lands in `<target>/<profile>/`, and the epubveri binary
    // this harness drives is its sibling there, so the pair travels together
    // wherever cargo puts them. `root` is still right for repo *inputs* (the
    // corpus fixtures); it is only the outputs that move.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| root.join("target/release"));
    // One level above `release/`, as before: this binary is itself called
    // `hostile` and lives in `exe_dir`, so building the fixtures beside it
    // asks to mkdir over an existing file.
    let out = flag("--out")
        .and_then(|i| args.get(i))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            exe_dir
                .parent()
                .unwrap_or(exe_dir.as_path())
                .join("hostile")
        });
    let bin = flag("--bin")
        .and_then(|i| args.get(i))
        .map(PathBuf::from)
        .unwrap_or_else(|| exe_dir.join("epubveri"));
    let timeout = Duration::from_secs(
        flag("--timeout")
            .and_then(|i| args.get(i))
            .and_then(|s| s.parse().ok())
            .unwrap_or(120),
    );

    if !bin.is_file() {
        eprintln!("no validator at {} — cargo build --release", bin.display());
        std::process::exit(2);
    }
    std::fs::create_dir_all(&out).expect("create output dir");

    eprintln!("generating into {}", out.display());
    gen_xml_depth(&out);
    gen_xml_depth_hidden(&out);
    gen_zip_bomb(&out);
    gen_css_nesting(&out);
    gen_xxe(&out);
    gen_entity_expansion(&out);
    gen_attribute_count(&out);
    gen_attribute_heavy(&out);
    gen_element_count(&out);
    gen_book_budget(&out);
    gen_multibyte_equals(&out);
    gen_big_image(&out);
    gen_entry_count(&out);
    gen_finding_count(&out);
    if scale {
        gen_scale(&out);
    }

    let mut files: Vec<PathBuf> = std::fs::read_dir(&out)
        .expect("read output dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "epub"))
        .collect();
    files.sort();

    let mut failed = 0usize;
    for f in &files {
        let name = f
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let expect = if name.starts_with("refuse-") {
            Expect::Refuse
        } else if name.starts_with("accept-") {
            Expect::Accept
        } else {
            Expect::Survive
        };
        match run_one(&bin, f, timeout, expect) {
            Outcome::Ok(d) if name.starts_with("scale-") => {
                println!("  ok    {name:<22} {:.2}s", d.as_secs_f64())
            }
            Outcome::Ok(_) => println!("  ok    {name:<22}"),
            Outcome::Abort(why) => {
                println!("  FAIL  {name:<22} ABORT ({why})");
                failed += 1;
            }
            Outcome::Panic => {
                println!("  FAIL  {name:<22} PANIC");
                failed += 1;
            }
            Outcome::Timeout => {
                println!("  FAIL  {name:<22} TIMEOUT (>{}s)", timeout.as_secs());
                failed += 1;
            }
            Outcome::Accepted => {
                println!("  FAIL  {name:<22} ACCEPTED (reported valid; a guard is gone)");
                failed += 1;
            }
            Outcome::Refused => {
                println!("  FAIL  {name:<22} REFUSED (honest input rejected; a false positive)");
                failed += 1;
            }
        }
    }

    if failed > 0 {
        eprintln!("hostile corpus: {failed} failure(s) above");
        std::process::exit(1);
    }
    println!("hostile corpus: no aborts, panics or timeouts, and every verdict as expected");
}
