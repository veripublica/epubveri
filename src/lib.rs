//! epubveri — a pure-Rust EPUB validator.
//!
//! A small, fast, JVM-free, embeddable alternative to epubcheck. It combines
//! hand-coded structural checks (OCF/mimetype, container, OPF metadata,
//! manifest/spine integrity, broken references, EPUB 3 navigation) with
//! RELAX NG, XPath, and Schematron engines for the XHTML/SVG content model,
//! and reports findings with epubcheck-style message IDs (`RSC-…`, `OPF-…`,
//! `HTM-…`, …). A WebAssembly build ships separately as the `epubveri-wasm`
//! crate.

// No unsafe code exists in this crate, and a validator that parses hostile
// input has no reason to grow any: this makes that a compile error rather
// than a convention.
#![forbid(unsafe_code)]

/// The crate version, carrying git build metadata (`+<short-hash>[.dirty]`)
/// when built from a checkout — the one string the CLI's `-V`, this crate's
/// embedders, and the wasm binding's `version()` all print (veripublica
/// conventions v0.5, CLI.md §3.1). A build with no git (e.g. a crates.io
/// tarball) falls back silently to the plain SemVer, set by `build.rs`.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), env!("EPUBVERI_BUILD"));

pub(crate) mod aria_roles;
pub(crate) mod attr_values;
pub(crate) mod attrs;
pub mod cmt;
pub mod css;
mod css2;
pub mod dict;
pub mod edupub;
pub mod encoding;
pub mod envelope;
pub mod explain;
pub mod filename;
pub mod foreign;
pub(crate) mod forms;
mod host;
pub mod htm;
pub mod ids;
pub mod image;
pub mod indexes;
pub mod layout;
pub mod mathml;
pub mod navdoc;
pub mod ncx;
mod nfc;
pub mod ocf;
pub mod opf;
pub mod previews;
pub(crate) mod refspell;
pub mod regionnav;
pub mod renditions;
pub mod report;
pub mod rng;
pub mod schematron;
pub mod smil;
pub mod ssv;
pub mod svg;
pub mod url;
pub mod xmlext;
pub mod xmlguard;
pub mod xmlname;
use crate::xmlext::NodeExt;
pub mod xpath;

use std::path::Path;

use report::Report;

/// A quick, non-reporting peek at an OPF's own declared `version`
/// attribute - used only to decide whether multiple rootfiles are the
/// legitimate EPUB 3 Multiple Renditions feature or an EPUB 2 error
/// (PKG-013); the real, fully-reporting parse happens in `opf::check`.
fn peek_opf_version(ocf: &mut ocf::Ocf, opf_path: &str) -> Option<String> {
    let bytes = ocf.read(opf_path)?;
    let text = crate::encoding::decode_xml(&bytes);
    let doc = ocf::parse_xml(&text).ok()?;
    doc.root_element().attr_no_ns("version").map(String::from)
}

/// The `dc:type` values of a package document, trimmed, in document order.
/// What epubcheck's `PackageDocumentPeekerHandler` collects before it picks a
/// validation profile.
fn peek_dc_types(ocf: &mut ocf::Ocf, opf_path: &str) -> Vec<String> {
    let Some(bytes) = ocf.read(opf_path) else {
        return Vec::new();
    };
    let text = crate::encoding::decode_xml(&bytes);
    let Ok(doc) = ocf::parse_xml(&text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| {
            n.is_element()
                && n.tag_name().name() == "type"
                && n.tag_name().namespace() == Some("http://purl.org/dc/elements/1.1/")
                && n.ancestors().any(|a| a.tag_name().name() == "metadata")
        })
        .map(|n| crate::xmlext::trim_xml_space(n.text().unwrap_or("")).to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// The profile epubcheck validates an EPUB 3 publication under: the one a
/// `dc:type` implies, in its own order of precedence, or else the one asked
/// for (`EPUBProfile.makeTypeCompatible`). `None` is the default profile.
fn type_compatible_profile(
    types: &[String],
    requested: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    let has = |t: &str| types.iter().any(|x| x.eq_ignore_ascii_case(t));
    for (ty, profile) in [
        ("dictionary", "dict"),
        ("edupub", "edupub"),
        ("index", "idx"),
        ("preview", "preview"),
    ] {
        if has(ty) {
            return (requested != Some(profile)).then_some((ty, profile));
        }
    }
    None
}

/// The EPUB extension-spec profiles this tool recognizes, matching epubcheck's
/// own `--profile` values. Public because the CLI validates its `--profile`
/// argument against exactly this list, and PKG-023 asks the same question of
/// the same list — two callers, one answer, so there is only one list to
/// change when a profile is added.
pub const PROFILES: [&str; 4] = ["dict", "edupub", "idx", "preview"];

/// Optional validation settings. `Options::default()` is exactly the behavior
/// of [`validate_bytes`] — no profile, advisory off — so passing it changes
/// nothing.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// EPUB extension-spec profile — see [`validate_bytes_with_profile`].
    pub profile: Option<String>,
    /// Validate against this EPUB version (`"2"` or `"3"`) whatever the
    /// package document declares — epubcheck's `-v` flag. When it disagrees
    /// with the declared version, PKG-001 reports the disagreement and the
    /// *requested* version wins, as epubcheck does; expect a long report,
    /// since a 3.0 book checked as 2.0 breaks a great many EPUB 2 rules.
    /// `None` (the default) validates every book as the version it declares,
    /// which is what whole-EPUB validation normally wants.
    pub epub_version: Option<String>,
    /// Enable opt-in *advisory* checks: currently unknown CSS property and
    /// descriptor names (`ADV-*`, `Usage` severity, via the `styloria`
    /// validator). Off by default, and with it off the output is byte-identical
    /// to before. epubcheck has no verdict on these, so they are never on by
    /// default — this is the "beyond epubcheck's verdict is opt-in, never
    /// default" stance made concrete.
    pub advisory: bool,
}

/// Check one stylesheet's text by the rules epubveri applies to an inline
/// `<style>`, with no book around it: what [`validate_bytes`] would report
/// about this CSS were it the content of a `<style>` element, except for the
/// urls.
///
/// For a tool that writes CSS into a book and wants to know beforehand that
/// the CSS adds no finding. It checks the text it is given; it does not
/// validate a book.
///
/// - Every finding is located at `label`, the name the caller gives the text
///   (`"--css"`, say), and positioned by line and column within `css`.
/// - `options.advisory` adds the `ADV-*` checks, as in [`validate_bytes_with_options`].
/// - `options.epub_version` picks the rules: `"2"` (or anything starting
///   with `2`) checks as EPUB 2, and anything else, `None` included, as
///   EPUB 3. A stylesheet declares no version, and EPUB 3 is the current one.
/// - `options.profile` has no bearing on a stylesheet and is ignored.
///
/// **Where a url leads is not checked.** Whether it names a resource that
/// exists, is declared, or stays inside the container depends on the
/// document the CSS sits in, and the same text can go into documents in
/// different folders. A url wrong on its face is still reported: a `file:`
/// url (RSC-030), an empty `@font-face` src (CSS-002), a url that does not
/// parse (RSC-020). [`style_text_urls`]
/// lists every url, so the caller can decide what to do with them.
pub fn check_style_text(css: &str, label: &str, options: &Options) -> Report {
    let is_epub3 = !options
        .epub_version
        .as_deref()
        .is_some_and(|v| v.starts_with('2'));
    let mut report = Report::new();
    css::check_without_book(css, label, options.advisory, is_epub3, &mut report);
    report
}

/// One url in a stylesheet's text, as [`style_text_urls`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleTextUrl {
    /// The url as CSS reads it, escapes decoded and not made absolute: the
    /// same form a finding's `params[0]` carries for a url. A malformed
    /// unquoted `url(…)`, which CSS reads no url out of, is given as its
    /// source text.
    pub url: String,
    /// Where the url's construct (`url(…)`, or the string after `@import`)
    /// starts in the text.
    pub position: report::Position,
}

/// Every url a stylesheet's text refers to, at any depth, in source order:
/// `url(…)` and `src(…)`, `@import` targets, and the url strings of
/// `image-set()`. A `@namespace` URI is left out; it names a namespace and
/// nothing is fetched from it.
///
/// The companion of [`check_style_text`], which checks no url.
pub fn style_text_urls(css: &str) -> Vec<StyleTextUrl> {
    let (sheet, _) = styloria::parse_stylesheet(css);
    styloria::url_references(&sheet)
        .into_iter()
        .filter(|u| !matches!(u.context, styloria::UrlContext::Namespace))
        .map(|u| StyleTextUrl {
            url: u.url.into_owned(),
            position: report::Position::of_offset(css, u.span.start),
        })
        .collect()
}

/// Validate raw EPUB bytes and return a [`Report`].
pub fn validate_bytes(bytes: Vec<u8>) -> Report {
    validate_bytes_with_options(bytes, &Options::default())
}

/// Validate raw EPUB bytes under a specific EPUB extension-spec profile,
/// matching real epubcheck's `--profile <name>` CLI flag (`"dict"`,
/// `"edupub"`, `"idx"`, `"preview"`, or `None`/anything else for default
/// behavior). A profile only ever *forces the "this publication must
/// declare itself as X" gating check* for a book that would otherwise be
/// silently treated as a plain, unrelated publication - it never
/// overrides or duplicates the checks a real `dc:type`/content-based
/// declaration already triggers on its own. Unrecognized profile names
/// are accepted and simply behave like `None` (permissive, matching the
/// project's general design principle: this project doesn't second-
/// guess or reject its own inputs).
pub fn validate_bytes_with_profile(bytes: Vec<u8>, profile: Option<&str>) -> Report {
    validate_bytes_with_options(
        bytes,
        &Options {
            profile: profile.map(String::from),
            ..Options::default()
        },
    )
}

/// Validate raw EPUB bytes under explicit [`Options`] (profile + advisory).
pub fn validate_bytes_with_options(bytes: Vec<u8>, options: &Options) -> Report {
    let mut report = Report::new();
    let mut container = match ocf::open(bytes, &mut report) {
        Some(c) => c,
        None => return report,
    };
    ocf::check_signatures(&mut container, &mut report);
    let opf_paths = ocf::find_rootfiles(&mut container, &mut report);
    validate_container(container, opf_paths, options, report)
}

fn validate_container(
    mut container: ocf::Ocf,
    opf_paths: Vec<String>,
    options: &Options,
    mut report: Report,
) -> Report {
    // `encryption.xml`'s content model is version-dependent, so the rootfiles
    // have to be found first (issue #88). Measured against epubcheck 5.3.0, one
    // book per shape: an empty `<enc:EncryptedData>` is "missing required
    // element enc:EncryptionMethod" at 2.0 and "... enc:CipherData" at 3.0,
    // because `schema/20/rng/xenc-schema.rng` requires the method and makes the
    // cipher optional while `schema/30/mod/security/xenc-schema.rnc` does the
    // reverse. Moving this call is free: push order does not survive
    // `sort_by_document_order` below.
    //
    // `None` when no rootfile parsed - the version is genuinely unknown then,
    // and the check applies only the rules both versions share rather than
    // guessing one and inventing an error under uncertainty.
    let epub3 = opf_paths
        .first()
        .and_then(|p| peek_opf_version(&mut container, p))
        .map(|v| v.starts_with('3'));
    ocf::check_encryption(&mut container, &opf_paths, &mut report, epub3);
    // OPF-064: at EPUB 3, a `dc:type` of the first package document selects
    // the profile, overriding the one asked for, and epubcheck says so once.
    // The override is real, not only a message: `--profile edupub` on a
    // dictionary is validated as a dictionary there, so it is here.
    let validated_as_3 = match options.epub_version.as_deref() {
        Some(v) => v.starts_with('3'),
        None => epub3 == Some(true),
    };
    // EPUB 2 allows UTF-16 in every XML file (OCF 2.0.1 § 1.3), so the
    // grade waits for the version too.
    ocf::check_meta_inf_encodings(&mut container, &opf_paths, validated_as_3, &mut report);
    // container.xml against its schema, picked by the version validated as
    // (so `-v` moves it, as it moves epubcheck's `OCFMetaFileChecker`).
    ocf::check_container_schema(&mut container, &opf_paths, validated_as_3, &mut report);
    // OCF 2.0.1 § 3.3 forbids fewer characters than EPUB 3.3 and lets two
    // names differ only by normalization, so those findings wait for it too.
    ocf::check_epub3_names(&container, validated_as_3, &mut report);
    ocf::check_ocf2_meta_files(&mut container, validated_as_3, &mut report);
    let requested = options.profile.as_deref().filter(|p| PROFILES.contains(p));
    // "The first package document" is the first one *declaring a type*:
    // `OCFCheckerState.getPublicationTypes()` returns the first entry of a
    // map that only typed packages enter (`addType`, and only for a type
    // `PublicationType` knows). So a multi-rendition book whose first
    // rendition has no `dc:type` takes its profile from the next one, and
    // every rendition is validated under it; OPF-064 still points at the
    // first rootfile (measured on 5.4.0 with epubcheck's
    // `edupub-multiple-renditions-dctype-missing-for-rendition-error`
    // fixture, its rootfiles swapped).
    let switched = if validated_as_3 {
        const KNOWN: [&str; 5] = ["epub", "dictionary", "edupub", "index", "preview"];
        let first_typed = opf_paths.iter().find_map(|p| {
            let types = peek_dc_types(&mut container, p);
            types
                .iter()
                .any(|t| KNOWN.iter().any(|k| t.eq_ignore_ascii_case(k)))
                .then_some(types)
        });
        first_typed
            .and_then(|types| type_compatible_profile(&types, requested))
            .zip(opf_paths.first())
            .map(|(sw, p)| (p.clone(), sw))
    } else {
        None
    };
    let effective;
    let options = match &switched {
        Some((opf_path, (ty, profile))) => {
            report.push_at_rule(
                ids::OPF_064,
                report::Severity::Info,
                format!("the package declares dc:type \"{ty}\", so it is validated under the {profile} profile"),
                opf_path.as_str(),
                "opf.package.profile_from_dc_type",
                vec![ty.to_string(), profile.to_string()],
            );
            effective = Options {
                profile: Some(profile.to_string()),
                ..options.clone()
            };
            &effective
        }
        None => options,
    };
    // Usually a single rootfile; a multi-rendition package (e.g. EDUPUB
    // with a reflowable + fixed-layout rendition) legitimately declares
    // more than one, each validated as its own, independent OPF.
    for opf_path in &opf_paths {
        opf::check(&mut container, opf_path, options, &mut report);
    }
    // Checked once for the whole publication (not per-rendition): the
    // multi-rendition dc:type cardinality cross-check reads
    // META-INF/metadata.xml, which no single opf::check call ever sees.
    if opf_paths.len() > 1 {
        // Multiple Renditions is an EPUB 3-only feature - a real EPUB 2
        // fixture with two rootfiles (both declaring version="2.0")
        // expects only PKG-013, none of the multi-rendition machinery
        // below (which doesn't apply to EPUB 2 at all).
        let all_epub3 = opf_paths
            .iter()
            .all(|p| peek_opf_version(&mut container, p).is_some_and(|v| v.starts_with('3')));
        if all_epub3 {
            edupub::check_multi_rendition_dc_type(&mut container, &opf_paths, &mut report);
            renditions::check(&mut container, &mut report);
        } else if validated_as_3 {
            report.push_rule(
                ids::PKG_013,
                report::Severity::Error,
                "container.xml declares more than one rootfile outside of EPUB 3 Multiple Renditions",
                "ocf.container.multiple_rootfiles",
                vec![],
            );
        } else {
            // OCF 2.0.1 § 3.5.1: "Only one <rootfile> element with a
            // media-type of "application/oebps-package+xml" SHOULD be
            // included", and the first is the EPUB rootfile. A SHOULD is a
            // warning (epub-test-books, `Section3.5.1/rootfile-two-opf`);
            // epubcheck 5.4.0 reports an error.
            report.push_rule(
                ids::PKG_013,
                report::Severity::Warning,
                "container.xml declares more than one package document; OCF 2.0.1 recommends \
                 one, and the first is the publication's",
                "ocf.container.multiple_rootfiles_epub2",
                vec![],
            );
        }
    }
    // Reported after the checks, not inside `Ocf::read`: a resource read
    // from several call sites is one finding, and `read` has no `Report`.
    ocf::check_resource_limits(&container, &mut report);
    ocf::check_mimetype_stored(&container, &mut report);
    // Bound the RNG engine's pattern-interning cache (see
    // `rng::pattern::clear_intern_cache`) to roughly one book's working set,
    // rather than letting it grow for the life of a long-lived embedded
    // process validating many books.
    rng::clear_intern_cache();
    // Present findings in document order, not check-execution order (#32).
    report.sort_by_document_order();
    report
}

/// Validate a packaged EPUB or an unpacked EPUB directory.
pub fn validate_path(path: &Path) -> std::io::Result<Report> {
    validate_path_with_options(path, &Options::default())
}

/// Validate a packaged EPUB or an unpacked EPUB directory under a specific EPUB extension-spec
/// profile - see [`validate_bytes_with_profile`].
pub fn validate_path_with_profile(path: &Path, profile: Option<&str>) -> std::io::Result<Report> {
    validate_path_with_options(
        path,
        &Options {
            profile: profile.map(String::from),
            ..Options::default()
        },
    )
}

/// Validate a packaged EPUB or an unpacked EPUB directory under explicit [`Options`] (profile + advisory).
pub fn validate_path_with_options(path: &Path, options: &Options) -> std::io::Result<Report> {
    #[cfg(not(target_arch = "wasm32"))]
    if path.metadata()?.is_dir() {
        let mut report = Report::new();
        let (container, paths) = ocf::open_directory(path, &mut report)?;
        return Ok(validate_container(container, paths, options, report));
    }
    let mut report = validate_bytes_with_options(std::fs::read(path)?, options);
    // The file's own extension - a filesystem-level concern `validate_bytes`
    // alone can't see, since it only ever receives raw bytes with no filename
    // attached. epubcheck's `OCFExtensionChecker` splits three ways:
    //
    //   ".epub"            -> fine
    //   ".EPUB"/".ePub"    -> PKG-016, the right extension in the wrong case
    //   anything else      -> PKG-024 (usage) on EPUB 3, PKG-017 (warning) on
    //                         EPUB 2 - same condition, different ID and
    //                         severity per version
    //
    // The version split is why `Report` carries `epub_version`: it is decided
    // inside the package document, which this layer never sees. With no
    // version at all (an unreadable or version-less book) there is nothing to
    // choose between, and the extension is the least of that book's problems -
    // so say nothing rather than guess.
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && ext != "epub"
    {
        if ext.eq_ignore_ascii_case("epub") {
            report.push_rule(
                ids::PKG_016,
                report::Severity::Warning,
                "the file extension should be lowercase \".epub\"",
                "ocf.file.extension_not_lowercase",
                vec![],
            );
        } else if let Some(version) = report.epub_version.clone() {
            let (id, severity) = if version.starts_with('3') {
                (ids::PKG_024, report::Severity::Usage)
            } else {
                (ids::PKG_017, report::Severity::Warning)
            };
            report.push_rule(
                id,
                severity,
                format!("\".{ext}\" is an uncommon extension for an EPUB file"),
                "ocf.file.uncommon_extension",
                vec![ext.to_string()],
            );
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    /// Builds a minimal, otherwise-valid EPUB 2 in memory whose one content
    /// document has the issue-#23 shape: an XHTML 1.1 DOCTYPE (so `&nbsp;`
    /// is declared by the DTD it references), a `&nbsp;` in the text, and an
    /// `id` the NCX points at. Sigil writes exactly this by default.
    fn epub2_with_dtd_entities(title: &str) -> Vec<u8> {
        epub2_with_body(title, "")
    }

    /// The same book with extra markup appended to the body - for checks
    /// about the content document's own contents rather than its encoding.
    fn epub2_with_link(extra_body: &str) -> Vec<u8> {
        epub2_with_body("C1", extra_body)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn unpacked_book_uses_the_same_checks_and_relative_paths() {
        use std::fs;

        let dir = std::env::temp_dir().join(format!("epubveri-unpacked-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let book = epub3_minimal();
        zip::ZipArchive::new(std::io::Cursor::new(&book))
            .unwrap()
            .extract(&dir)
            .unwrap();
        fs::write(dir.join("extra source.opf"), "ignored").unwrap();
        fs::write(dir.join("OEBPS/extra chapter.xhtml"), "<html>").unwrap();
        fs::write(dir.join("META-INF/signatures.xml"), "ignored").unwrap();
        fs::write(dir.join("mimetype"), "ignored").unwrap();
        #[cfg(unix)]
        {
            fs::create_dir(dir.join("tessdata_best")).unwrap();
            std::os::unix::fs::symlink("../../outside", dir.join("tessdata_best/deu.traineddata"))
                .unwrap();
        }
        let packed = crate::validate_bytes(book);
        let unpacked = crate::validate_path(&dir).unwrap();
        assert!(unpacked.is_valid());
        assert_eq!(packed.render_human(), unpacked.render_human());

        fs::write(dir.join("OEBPS/ch1.xhtml"), "<html>").unwrap();
        let report = crate::validate_path(&dir).unwrap();
        assert!(!report.is_valid());
        assert!(report.messages.iter().any(|m| {
            m.location.as_deref() == Some("OEBPS/ch1.xhtml") && m.xml_error.is_some()
        }));
        #[cfg(unix)]
        {
            fs::remove_file(dir.join("OEBPS/ch1.xhtml")).unwrap();
            let missing = crate::validate_path(&dir).unwrap();
            assert!(missing.messages.iter().any(|m| m.id == "RSC-001"));
            std::os::unix::fs::symlink("../../outside", dir.join("OEBPS/ch1.xhtml")).unwrap();
            assert!(crate::validate_path(&dir).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// A minimal valid EPUB 3, for checks whose behaviour differs by version.
    fn epub3_minimal() -> Vec<u8> {
        epub3_with_container(None)
    }

    /// The same book with `META-INF/container.xml` replaced - for checks that
    /// live in the container document itself, where the rest of the book has
    /// to stay valid so nothing else reports.
    fn epub3_with_container(container: Option<&str>) -> Vec<u8> {
        const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
        const NAV: &str = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head>
<body><nav epub:type="toc"><ol><li><a href="ch1.xhtml">C</a></li></ol></nav></body></html>"#;
        const CH1: &str = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>C</title></head><body><p>x</p></body></html>"#;
        const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("META-INF/container.xml", container.unwrap_or(CONTAINER)),
                ("OEBPS/content.opf", OPF),
                ("OEBPS/nav.xhtml", NAV),
                ("OEBPS/ch1.xhtml", CH1),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// `book` with extra empty entries appended, each named as given.
    fn with_extra_entries(book: Vec<u8>, extra: &[&str]) -> Vec<u8> {
        let mut src = zip::ZipArchive::new(std::io::Cursor::new(book)).unwrap();
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            for i in 0..src.len() {
                z.raw_copy_file(src.by_index(i).unwrap()).unwrap();
            }
            for name in extra {
                z.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                z.write_all(b"x").unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// OCF 2.0.1 § 3.3 forbids fewer characters than EPUB 3.3 and lets two
    /// names differ only by normalization; case folding makes two names one
    /// in both (epub-test-books, `epub-2.0.1/ocf/Section3.3`).
    #[test]
    fn epub3_file_name_rules_wait_for_the_version() {
        let ids = |book: Vec<u8>, extra: &[&str]| -> Vec<&'static str> {
            let mut v: Vec<_> = crate::validate_bytes(with_extra_entries(book, extra))
                .messages
                .iter()
                .map(|m| m.id)
                .filter(|id| [crate::ids::PKG_009, crate::ids::OPF_060].contains(id))
                .collect();
            v.sort_unstable();
            v
        };
        let pipe = ["OEBPS/a|b.png"];
        let twins = ["OEBPS/\u{e9}.png", "OEBPS/e\u{301}.png"];
        let cased = ["OEBPS/A.png", "OEBPS/a.png"];
        let star = ["OEBPS/a*b.png"];
        assert_eq!(ids(epub3_minimal(), &pipe), [crate::ids::PKG_009]);
        assert!(ids(epub2_with_link(""), &pipe).is_empty());
        assert_eq!(ids(epub3_minimal(), &twins), [crate::ids::OPF_060]);
        assert!(ids(epub2_with_link(""), &twins).is_empty());
        for book in [epub3_minimal(), epub2_with_link("")] {
            assert_eq!(ids(book.clone(), &cased), [crate::ids::OPF_060]);
            assert_eq!(ids(book, &star), [crate::ids::PKG_009]);
        }
    }

    fn epub2_with_body(title: &str, extra_body: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            z.start_file("mimetype", stored).unwrap();
            z.write_all(b"application/epub+zip").unwrap();

            let opts = zip::write::SimpleFileOptions::default();
            let files: &[(&str, &str)] = &[
                (
                    "META-INF/container.xml",
                    r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#,
                ),
                (
                    "OEBPS/content.opf",
                    r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:x</dc:identifier>
    <dc:title>T</dc:title>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="s2" href="Text/Section0002.htm" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="s2"/></spine>
</package>"#,
                ),
                (
                    "OEBPS/toc.ncx",
                    r#"<?xml version="1.0"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="urn:uuid:x"/></head>
  <docTitle><text>T</text></docTitle>
  <navMap>
    <navPoint id="n1" playOrder="1">
      <navLabel><text>C1</text></navLabel>
      <content src="Text/Section0002.htm#sigil_toc_id_3"/>
    </navPoint>
  </navMap>
</ncx>"#,
                ),
            ];
            let content_doc = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n\
  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
<head><title>{title}</title></head>\n\
<body>\n\
<h1 class=\"MsoNormal\" id=\"sigil_toc_id_3\">Chapter&nbsp;One</h1>\n\
{extra_body}\n\
</body>\n\
</html>\n"
            );
            for (name, body) in files
                .iter()
                .copied()
                .chain([("OEBPS/Text/Section0002.htm", content_doc.as_str())])
            {
                z.start_file(name, opts).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// PKG-001 (#61): the caller can demand a version, and epubcheck's rule is
    /// that the demand wins — it reports the disagreement and then validates
    /// against what was asked for.
    ///
    /// The last assertion is the one that matters. Reporting PKG-001 while
    /// quietly carrying on with the declared version would look identical in
    /// any test that only counted messages, and would make `-v` a lie: the
    /// same invocation would mean one thing in epubcheck and another here,
    /// which defeats the compatibility the flag exists for.
    /// A `<rootfile>` that cannot say where the package document is gets its
    /// own message, rather than only contributing to "no usable rootfile
    /// found". Both were silently filtered out before, so a container.xml
    /// with a typo'd attribute name reported RSC-003 and left the user to
    /// guess which of the two mistakes they had made.
    #[test]
    fn a_rootfile_with_no_usable_full_path_says_so() {
        let container = |rootfile: &str| {
            format!(
                r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>{rootfile}</rootfiles>
</container>"#
            )
        };
        let ids = |rootfile: &str| {
            let r = crate::validate_bytes(epub3_with_container(Some(&container(rootfile))));
            r.messages
                .iter()
                .map(|m| m.id.to_string())
                .collect::<Vec<_>>()
        };
        const MT: &str = r#"media-type="application/oebps-package+xml""#;

        assert!(ids(&format!("<rootfile {MT}/>")).contains(&crate::ids::OPF_016.to_string()));
        assert!(
            ids(&format!(r#"<rootfile full-path="" {MT}/>"#))
                .contains(&crate::ids::OPF_017.to_string())
        );
        // Whitespace-only is empty too, matching epubcheck's `trim()`. The
        // old filter tested `is_empty()`, so "   " passed as a path and the
        // book was then reported for a missing OPF at that name.
        assert!(
            ids(&format!(r#"<rootfile full-path="   " {MT}/>"#))
                .contains(&crate::ids::OPF_017.to_string())
        );
        // Reported whatever the media type says: epubcheck's handler asks
        // for the path before it looks at the type, so a rootfile that is
        // wrong in both ways still hears about the path.
        assert!(
            ids(r#"<rootfile media-type="application/oops"/>"#)
                .contains(&crate::ids::OPF_016.to_string())
        );

        let clean = ids(&format!(
            r#"<rootfile full-path="OEBPS/content.opf" {MT}/>"#
        ));
        assert!(
            !clean
                .iter()
                .any(|id| id == crate::ids::OPF_016 || id == crate::ids::OPF_017),
            "a well-formed rootfile reports neither: {clean:?}"
        );
    }

    /// A book whose only package document is `opf`, beside a nav and one
    /// chapter.
    fn epub_with_opf_text(opf: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                (
                    "META-INF/container.xml",
                    r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                ("OEBPS/content.opf", opf),
                (
                    "OEBPS/nav.xhtml",
                    r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="ch1.xhtml">C</a></li></ol></nav></body></html>"#,
                ),
                (
                    "OEBPS/ch1.xhtml",
                    r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>C</title></head><body><p>x</p></body></html>"#,
                ),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// With several renditions, the profile comes from the first package
    /// that declares a type, not from the first package: an untyped first
    /// rendition before an edupub one is validated as edupub too, and
    /// OPF-064 points at the first rootfile. epubcheck 5.4.0 on its own
    /// multi-rendition fixture with the rootfiles swapped.
    #[test]
    fn the_first_typed_rendition_selects_the_profile() {
        let opf = |types: &str| {
            format!(
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>{types}
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
            )
        };
        let (untyped, edupub) = (opf(""), opf("<dc:type>edupub</dc:type>"));
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                (
                    "META-INF/container.xml",
                    r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:rendition="http://www.idpf.org/2013/rendition"><rootfiles><rootfile full-path="OEBPS/a.opf" media-type="application/oebps-package+xml"/><rootfile full-path="OEBPS/b.opf" media-type="application/oebps-package+xml" rendition:layout="pre-paginated"/></rootfiles></container>"#,
                ),
                ("OEBPS/a.opf", untyped.as_str()),
                ("OEBPS/b.opf", edupub.as_str()),
                (
                    "OEBPS/nav.xhtml",
                    r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="ch1.xhtml">C</a></li></ol></nav></body></html>"#,
                ),
                (
                    "OEBPS/ch1.xhtml",
                    r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>C</title></head><body><p>x</p></body></html>"#,
                ),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        let r = crate::validate_bytes(buf);
        let at = |pred: &dyn Fn(&crate::report::Message) -> bool| -> Vec<String> {
            r.messages
                .iter()
                .filter(|m| pred(m))
                .filter_map(|m| m.location.clone())
                .collect()
        };
        assert_eq!(at(&|m| m.id == crate::ids::OPF_064), ["OEBPS/a.opf"]);
        assert_eq!(
            at(&|m| m.text.contains("\"edupub\" is required")),
            ["OEBPS/a.opf"]
        );
    }

    /// OPF-064, and the override behind it, as epubcheck 5.4.0 does both
    /// (`EPUBProfile.makeTypeCompatible`): the first matching `dc:type`, in
    /// its order, case-insensitively, replaces the profile asked for.
    #[test]
    fn a_dc_type_selects_the_profile_and_says_so() {
        let run = |version: &str, types: &str, profile: Option<&str>| {
            let opf = format!(
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>{types}
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
            );
            let r = crate::validate_bytes_with_options(
                epub_with_opf_text(&opf),
                &crate::Options {
                    profile: profile.map(String::from),
                    ..Default::default()
                },
            );
            let switched: Vec<Vec<String>> = r
                .messages
                .iter()
                .filter(|m| m.id == crate::ids::OPF_064)
                .map(|m| m.params.clone())
                .collect();
            let edupub_type_required = r
                .messages
                .iter()
                .any(|m| m.text.contains("\"edupub\" is required"));
            (switched, edupub_type_required)
        };
        let t = |s: &str| format!("<dc:type>{s}</dc:type>");
        assert_eq!(
            run("3.0", &t("dictionary"), None).0,
            [["dictionary", "dict"]]
        );
        assert_eq!(
            run("3.0", &t(" Dictionary "), None).0,
            [["dictionary", "dict"]]
        );
        assert_eq!(run("3.0", &t("index"), None).0, [["index", "idx"]]);
        assert_eq!(run("3.0", &t("preview"), None).0, [["preview", "preview"]]);
        // Precedence: a dictionary wins over an edupub.
        assert_eq!(
            run("3.0", &(t("edupub") + &t("dictionary")), None).0,
            [["dictionary", "dict"]]
        );
        // Asked for already: nothing to say.
        assert!(run("3.0", &t("dictionary"), Some("dict")).0.is_empty());
        // No profile type, or EPUB 2: nothing either.
        assert!(run("3.0", &t("novel"), None).0.is_empty());
        assert!(run("2.0", &t("dictionary"), None).0.is_empty());
        // The override is real: asked to check a dictionary as an edupub,
        // epubcheck checks it as a dictionary and never asks for the edupub
        // dc:type.
        let (switched, edupub_required) = run("3.0", &t("dictionary"), Some("edupub"));
        assert_eq!(switched, [["dictionary", "dict"]]);
        assert!(!edupub_required);
    }

    #[test]
    fn a_requested_epub_version_wins_over_the_declared_one() {
        let check = |bytes: Vec<u8>, requested: Option<&str>| {
            crate::validate_bytes_with_options(
                bytes,
                &crate::Options {
                    epub_version: requested.map(String::from),
                    ..Default::default()
                },
            )
        };
        let pkg_001 = |r: &crate::report::Report| {
            r.messages
                .iter()
                .filter(|m| m.id == crate::ids::PKG_001)
                .count()
        };

        assert_eq!(pkg_001(&check(epub2_with_dtd_entities("C1"), None)), 0);
        assert_eq!(
            pkg_001(&check(epub2_with_dtd_entities("C1"), Some("2"))),
            0,
            "agreeing with the book is not a disagreement"
        );
        assert_eq!(pkg_001(&check(epub2_with_dtd_entities("C1"), Some("3"))), 1);

        // The EPUB 2 book, checked as EPUB 3, is now held to an EPUB 3 rule
        // it was never subject to before - so the override reached the rules
        // and not just the message.
        let forced = check(epub2_with_dtd_entities("C1"), Some("3"));
        assert!(
            forced
                .messages
                .iter()
                .any(|m| m.rule == Some("opf.package.missing_nav_document")),
            "a book validated as EPUB 3 must be asked for a nav document; got {:?}",
            forced.messages.iter().map(|m| m.rule).collect::<Vec<_>>()
        );
        assert!(
            !check(epub2_with_dtd_entities("C1"), None)
                .messages
                .iter()
                .any(|m| m.rule == Some("opf.package.missing_nav_document")),
            "and must not be, without the override"
        );
    }

    /// PKG-023 keys on the version being *validated against*, not the one the
    /// book declares - which is why it lives next to that decision rather
    /// than beside the call site. An EPUB 3 book forced to EPUB 2 has no
    /// profiles either.
    #[test]
    fn a_profile_is_reported_against_the_version_being_validated() {
        let report = crate::validate_bytes_with_options(
            epub3_minimal(),
            &crate::Options {
                profile: Some("edupub".to_string()),
                epub_version: Some("2".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(
            report
                .messages
                .iter()
                .filter(|m| m.id == crate::ids::PKG_023)
                .count(),
            1
        );
    }

    /// PKG-023: validation profiles are an EPUB 3 feature, so `--profile` on
    /// an EPUB 2 book quietly does nothing. epubcheck says so, rather than
    /// leaving the user to believe their profile ran.
    ///
    /// The third case is the one worth having a test for: an unrecognized
    /// profile name already means "the default profile" everywhere else in
    /// this tool, so reporting it here would describe a request the user
    /// never successfully made.
    #[test]
    fn a_profile_requested_for_an_epub2_book_is_reported_as_not_applying() {
        let count = |bytes: Vec<u8>, profile: Option<&str>| {
            crate::validate_bytes_with_profile(bytes, profile)
                .messages
                .iter()
                .filter(|m| m.id == crate::ids::PKG_023)
                .count()
        };
        assert_eq!(count(epub2_with_dtd_entities("C1"), Some("edupub")), 1);
        assert_eq!(count(epub2_with_dtd_entities("C1"), None), 0);
        assert_eq!(
            count(epub2_with_dtd_entities("C1"), Some("nonsense")),
            0,
            "an unrecognized name is the default profile, not an ignored one"
        );
        assert_eq!(
            count(epub3_minimal(), Some("edupub")),
            0,
            "profiles do apply to EPUB 3"
        );
    }

    /// PKG-016/017/024 (#49): the three-way split on the container's own
    /// file extension. PKG-017 vs PKG-024 is decided by EPUB version, which
    /// is why `Report` carries `epub_version` - this layer has the filename
    /// and no OPF, the OPF layer has the version and no filename.
    #[test]
    fn container_file_extension_splits_by_version() {
        let dir = std::env::temp_dir().join(format!("epubveri-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ids_for = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            let r = crate::validate_path(&p).unwrap();
            let out: Vec<&str> = r
                .messages
                .iter()
                .map(|m| m.id)
                .filter(|id| id.starts_with("PKG-01") || *id == crate::ids::PKG_024)
                .collect();
            std::fs::remove_file(&p).ok();
            out
        };
        let epub2 = epub2_with_dtd_entities("C1");
        assert!(
            !ids_for("book.epub", &epub2).contains(&crate::ids::PKG_017),
            "a plain .epub extension is fine"
        );
        assert!(
            ids_for("book.EPUB", &epub2).contains(&crate::ids::PKG_016),
            "the right extension in the wrong case is PKG-016, not PKG-017"
        );
        assert!(
            ids_for("book.zip", &epub2).contains(&crate::ids::PKG_017),
            "an EPUB 2 book with a foreign extension is PKG-017 (warning)"
        );
        // The same condition on an EPUB 3 book carries the other ID, at usage
        // severity - the whole reason the version had to be plumbed through.
        let epub3 = epub3_minimal();
        assert!(
            ids_for("book.zip", &epub3).contains(&crate::ids::PKG_024),
            "an EPUB 3 book with a foreign extension is PKG-024 (usage)"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// HTM-045 (#56): an empty `href` resolves to the containing document.
    /// That is legal - so this is a usage hint, and must not turn into a
    /// broken-reference error. The paired assertion is the point: RSC-007
    /// firing here would mean we had started treating "" as a missing file.
    #[test]
    fn empty_href_is_a_usage_hint_not_a_broken_reference() {
        let report = crate::validate_bytes(epub2_with_link("<p><a href=\"\">self</a></p>"));
        assert!(
            report.messages.iter().any(|m| m.id == crate::ids::HTM_045),
            "an empty href should draw HTM-045; got {:?}",
            report.messages.iter().map(|m| &m.id).collect::<Vec<_>>()
        );
        assert!(
            !report.messages.iter().any(|m| m.id == crate::ids::RSC_007),
            "an empty href is a self-reference, not a missing resource"
        );
        // A real relative link stays silent.
        let ok = crate::validate_bytes(epub2_with_link("<p><a href=\"#sigil_toc_id_3\">x</a></p>"));
        assert!(
            !ok.messages.iter().any(|m| m.id == crate::ids::HTM_045),
            "a resolvable href must not draw HTM-045"
        );
    }

    /// Issue #23, the half that invents findings. The NCX fragment
    /// resolves - the `id` is right there on the `<h1>` - so no RSC-012 may
    /// be reported. Before the fix `&nbsp;` failed the parse, the id map
    /// came back empty via an `unwrap_or_default()`, and every fragment
    /// pointing into the document was called undefined: 1079 invented
    /// errors across a real 171-book shelf, 86% of all RSC-012 on it.
    #[test]
    fn epub2_dtd_entities_do_not_invent_broken_fragments() {
        let report = crate::validate_bytes(epub2_with_dtd_entities("C1"));
        let bogus: Vec<_> = report
            .messages
            .iter()
            .filter(|m| m.id == crate::ids::RSC_012)
            .map(|m| m.text.as_str())
            .collect();
        assert!(
            bogus.is_empty(),
            "the id 'sigil_toc_id_3' is defined; got {bogus:?}"
        );
    }

    /// Issue #23, the half that hides findings - the invisible one. A
    /// document that fails to parse has every DOM check on it skipped, and
    /// the book quietly validates clean.
    ///
    /// This asserts a *positive* observation on purpose: the obsolete
    /// `<font>` is a real defect sitting behind the `&nbsp;`, and RSC-005 can
    /// only fire if the document was actually read. Asserting the absence of
    /// something here would prove nothing - "no findings" is exactly what
    /// the bug produced.
    ///
    /// (The probe used to be an empty `<title>`, until the shelf run showed
    /// that is *valid* in EPUB 2 - XHTML 1.1 types `<title>` as `<text/>` and
    /// only `epub-xhtml-30.sch` asserts non-empty. The probe has to be a
    /// defect in the version the fixture actually declares.)
    #[test]
    fn epub2_dtd_entities_do_not_hide_the_document_from_dom_checks() {
        let report = crate::validate_bytes(epub2_with_link("<p>x <font>y</font></p>"));
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.id == crate::ids::RSC_005 && m.text.contains("font")),
            "the obsolete <font> behind the &nbsp; must still be seen; got {:?}",
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>()
        );
    }

    /// The document is valid given the DTD it declares, so it must not be
    /// reported as malformed - resurrecting the RSC-016 false positive
    /// v0.5.8 removed, on 690 documents across 48 books, is the one outcome
    /// worse than the bug.
    #[test]
    fn epub2_dtd_entities_are_not_reported_as_malformed() {
        let report = crate::validate_bytes(epub2_with_dtd_entities("C1"));
        let fatals: Vec<_> = report
            .messages
            .iter()
            .filter(|m| m.severity == crate::report::Severity::Fatal)
            .map(|m| (m.id, m.text.as_str()))
            .collect();
        assert!(fatals.is_empty(), "document is valid; got {fatals:?}");
    }

    /// The same book with the navigation document's `<body>` replaced.
    ///
    /// The nav's own content model had no route into these tests before:
    /// `epub3_with` varies `ch1.xhtml` and `epub3_with_container` the
    /// container, and neither reaches `navdoc`.
    fn epub3_with_nav(nav_body: &str) -> Vec<u8> {
        const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
        const CH1: &str = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>C</title></head><body><p>x</p></body></html>"#;
        const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let nav = format!(
            "<?xml version=\"1.0\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" \
             xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>T</title></head>\n\
             <body>{nav_body}</body></html>"
        );
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("META-INF/container.xml", CONTAINER),
                ("OEBPS/content.opf", OPF),
                ("OEBPS/nav.xhtml", nav.as_str()),
                ("OEBPS/ch1.xhtml", CH1),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// A `toc` nav so the book is otherwise well formed, plus whatever
    /// `page_list` says.
    fn nav_with_page_list(page_list: &str) -> String {
        format!(
            "<nav epub:type=\"toc\"><ol><li><a href=\"ch1.xhtml\">C</a></li></ol></nav>\
             <nav epub:type=\"page-list\"><ol>{page_list}</ol></nav>"
        )
    }

    fn nav_li_findings(page_list: &str) -> Vec<String> {
        let report = crate::validate_bytes(epub3_with_nav(&nav_with_page_list(page_list)));
        report
            .messages
            .iter()
            .filter(|m| m.rule.is_some_and(|r| r.starts_with("navdoc.li.")))
            .map(|m| m.text.clone())
            .collect()
    }

    /// Doitsu, MobileRead 374286 #281: an empty `<li>` in a `page-list` nav
    /// drew nothing from us and `element "li" incomplete` from epubcheck.
    #[test]
    fn an_empty_nav_li_is_reported() {
        assert_eq!(
            nav_li_findings("<li></li>"),
            vec!["element \"li\" incomplete; expected element \"a\" or \"span\"".to_string()]
        );
    }

    /// Whitespace is not a label either, and epubcheck says the same thing
    /// about it as about nothing at all - measured, not assumed.
    #[test]
    fn a_whitespace_only_nav_li_is_reported() {
        assert_eq!(
            nav_li_findings("<li>   </li>"),
            vec!["element \"li\" incomplete; expected element \"a\" or \"span\"".to_string()]
        );
    }

    /// Text where the label should be draws **two** findings from epubcheck,
    /// one for the text and one for the label still being absent. Asserting
    /// the pair rather than "at least one" is deliberate: a single-message
    /// version of this fix would pass a presence check.
    #[test]
    fn a_text_only_nav_li_reports_the_text_and_the_missing_label() {
        let found = nav_li_findings("<li>bare text</li>");
        assert_eq!(found.len(), 2, "expected both findings; got {found:?}");
        assert!(found.iter().any(|t| t.starts_with("text not allowed here")));
        assert!(
            found
                .iter()
                .any(|t| t.starts_with("element \"li\" incomplete"))
        );
    }

    /// The control, and the one that can fail in the other direction: a
    /// well-formed entry must stay silent. Without it nothing here would
    /// notice the fix firing on every book in the world.
    #[test]
    fn a_well_formed_nav_li_is_silent() {
        assert!(nav_li_findings("<li><a href=\"ch1.xhtml\">1</a></li>").is_empty());
    }

    /// The HTML4 `<body>` presentation attributes draw one RSC-005 each, all
    /// under `htm.obsolete_attribute` (the grammar's own finding is dropped),
    /// and a later fault in the same document is still reported. epubsana's
    /// `fix.body_link_colors` reads that rule key (2026-11-22).
    #[test]
    fn body_presentation_attributes_are_one_finding_each_under_one_rule() {
        let attrs = r#"alink="red" text="black" bgcolor="white" background="b.png""#;
        let body = format!(r#"<p {attrs}>x</p><p foo="x">y</p>"#);
        // The EPUB 2 builder's book is not clean on its own, so each book is
        // read against its control: same markup, no faults.
        for (v, book, control) in [
            ("3", epub3_with(&body), epub3_with("<p>x</p><p>y</p>")),
            (
                "2",
                epub2_with_body("T", &body),
                epub2_with_body("T", "<p>x</p><p>y</p>"),
            ),
        ] {
            let base = crate::validate_bytes(control).messages.len();
            let got = crate::validate_bytes(book).messages;
            let rules: Vec<_> = got.iter().map(|m| (m.id, m.rule.unwrap_or(""))).collect();
            let obsolete: Vec<_> = got
                .iter()
                .filter(|m| m.rule == Some("htm.obsolete_attribute"))
                .map(|m| m.params[0].as_str())
                .collect();
            assert_eq!(
                obsolete,
                ["alink", "text", "bgcolor", "background"],
                "EPUB {v}: {rules:?}"
            );
            // Four, and the later `foo` from the grammar: nothing doubled,
            // nothing hidden.
            let schema = got
                .iter()
                .filter(|m| m.rule == Some("opf.content_document.schema_violation"))
                .count();
            assert_eq!(schema, 1, "EPUB {v}: {rules:?}");
            assert_eq!(got.len(), base + 5, "EPUB {v}: {rules:?}");
        }
    }

    /// kepubverto's case: kepubify wraps the text of every `option` in a Kobo
    /// `span`, which HTML's customizable `select` allows. EPUB 3 takes it and
    /// the rest of that content model with no finding; EPUB 2's XHTML 1.1
    /// `option` is still text only.
    #[test]
    fn customizable_select_is_valid_epub3_and_not_epub2() {
        let body = concat!(
            r#"<p><select><button><selectedcontent></selectedcontent></button>"#,
            r#"<option><span class="koboSpan" id="kobo.2.1">One. </span></option><hr/>"#,
            r#"<optgroup><legend>G</legend><div><option><div><b>Two</b></div></option></div></optgroup>"#,
            r#"<div><option value="v">Three</option></div></select></p>"#
        );
        let control = crate::validate_bytes(epub3_with("<p>x</p>")).messages.len();
        let got = crate::validate_bytes(epub3_with(body)).messages;
        let ids: Vec<_> = got
            .iter()
            .map(|m| (m.id, m.rule.unwrap_or(""), &m.text))
            .collect();
        assert_eq!(got.len(), control, "{ids:?}");

        let span = r#"<p><select><option><span>One</span></option></select></p>"#;
        let base = crate::validate_bytes(epub2_with_body("T", "<p>x</p>"))
            .messages
            .len();
        let got = crate::validate_bytes(epub2_with_body("T", span)).messages;
        let schema = got.iter().filter(|m| m.id == crate::ids::RSC_005).count();
        assert!(schema >= 1 && got.len() > base, "EPUB 2: {got:?}");
    }

    /// Builds a minimal EPUB 3 whose `ch1.xhtml` body is `body` - a
    /// manifest-declared, spine-referenced resource, so the checks actually
    /// read it, which is what the resource-limit fixtures below need.
    fn epub3_with(body: &str) -> Vec<u8> {
        const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
        const NAV: &str = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head>
<body><nav epub:type="toc"><ol><li><a href="ch1.xhtml">C</a></li></ol></nav></body></html>"#;
        const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let ch1 = format!(
            r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>C</title></head><body>{body}</body></html>"#
        );
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("META-INF/container.xml", CONTAINER),
                ("OEBPS/content.opf", OPF),
                ("OEBPS/nav.xhtml", NAV),
                ("OEBPS/ch1.xhtml", &ch1),
            ] {
                z.start_file(name, opts).unwrap();
                z.write_all(data.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    fn nested_body(depth: usize) -> String {
        format!(
            "{}<p>x</p>{}",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        )
    }

    /// The headline regression: before the guard this aborted the whole
    /// process with `fatal runtime error: stack overflow` from a ~1 KB
    /// file, inside what was then roxmltree's recursive tokenizer. A Rust stack
    /// overflow is `SIGABRT`, so an embedder could not catch it - the test
    /// passing at all *is* the assertion (a regression kills the runner,
    /// it does not fail an assert).
    #[test]
    fn pathological_nesting_does_not_abort_the_process() {
        let report = crate::validate_bytes(epub3_with(&nested_body(50_000)));
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.text.contains("nesting is deeper")),
            "expected the depth guard to report; got {:?}",
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>()
        );
    }

    /// Just past the limit is refused with a reason naming the limit -
    /// never silently dropped from the checks, which is the failure mode
    /// the 0.7.12-0.7.14 audits kept turning up.
    #[test]
    fn over_limit_nesting_is_reported_with_a_reason() {
        // html > body > divs > p is `depth + 3` levels, so this is one past it.
        let report =
            crate::validate_bytes(epub3_with(&nested_body(crate::xmlguard::MAX_XML_DEPTH - 2)));
        let hit = report
            .messages
            .iter()
            .find(|m| m.text.contains("nesting is deeper"))
            .expect("depth guard should report");
        assert_eq!(hit.severity, crate::report::Severity::Fatal);
    }

    /// The deepest document the guard accepts must also *validate* on the
    /// stack a test thread gets. In a debug build roxmltree 0.21.1's recursion
    /// cost ~20x more stack, and a 2 MiB thread aborted at 125 levels (found by
    /// epubsana, 2026-09-23): under the limit, and invisible here because no
    /// test parsed anything that deep. An abort here means a walk of the tree
    /// has grown to cost more than this thread has.
    #[test]
    fn the_deepest_accepted_document_validates_on_a_test_thread() {
        // html > body > divs > p is `depth + 3` levels: exactly the limit.
        let body = nested_body(crate::xmlguard::MAX_XML_DEPTH - 3);
        let report = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || crate::validate_bytes(epub3_with(&body)))
            .unwrap()
            .join()
            .unwrap();
        assert!(
            !report
                .messages
                .iter()
                .any(|m| m.text.contains("not parsed")),
            "a document at the limit must be parsed, not refused: {:?}",
            report.messages.iter().map(|m| &m.text).collect::<Vec<_>>()
        );
    }

    /// The false-positive direction, and the one that matters more: the
    /// deepest document across the 65-book shelf nests 24 elements, so a
    /// book at that depth must stay clean.
    #[test]
    fn real_world_nesting_depth_still_validates() {
        let report = crate::validate_bytes(epub3_with(&nested_body(24)));
        assert!(
            !report
                .messages
                .iter()
                .any(|m| m.text.contains("nesting is deeper")),
            "24-deep is the real-book worst case and must not trip the guard"
        );
    }

    /// A zip bomb: highly compressible bytes past the per-entry cap. Before
    /// the cap a 400 KB EPUB drove 1.3 GB of peak RSS and still reported
    /// VALID; now the read is bounded and the skipped resource is named.
    #[test]
    fn oversized_entry_is_reported_not_silently_skipped() {
        // A declared, spine-referenced content document past the cap: the
        // checks reach for it, so the cap is exercised on the read path.
        let big =
            "<p>".to_string() + &"A".repeat(crate::ocf::MAX_ENTRY_BYTES as usize + 1) + "</p>";
        let report = crate::validate_bytes(epub3_with(&big));
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.id == crate::ids::LIM_001
                    || m.text.contains("exceeds the 64 MiB size limit")),
            "expected LIM-001 for the oversized entry; got {:?}",
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>()
        );
    }

    /// Offset of `name`'s local file header in a built archive.
    fn local_header(epub: &[u8], name: &str) -> usize {
        (0..epub.len() - 30)
            .find(|&i| {
                epub[i..].starts_with(b"PK\x03\x04") && epub[i + 30..].starts_with(name.as_bytes())
            })
            .unwrap_or_else(|| panic!("no local header for {name}"))
    }

    /// Flip bytes inside `name`'s deflate stream, so inflating it fails.
    fn corrupt_deflate(mut epub: Vec<u8>, name: &str) -> Vec<u8> {
        let i = local_header(&epub, name);
        let n = u16::from_le_bytes([epub[i + 26], epub[i + 27]]) as usize;
        let m = u16::from_le_bytes([epub[i + 28], epub[i + 29]]) as usize;
        let data = i + 30 + n + m;
        for b in &mut epub[data + 2..data + 40] {
            *b ^= 0x5A;
        }
        epub
    }

    /// Write a wrong CRC into both of `name`'s headers; the data stays intact.
    fn wrong_crc(mut epub: Vec<u8>, name: &str) -> Vec<u8> {
        let i = local_header(&epub, name);
        epub[i + 14..i + 18].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        let c = (0..epub.len() - 46)
            .find(|&c| {
                epub[c..].starts_with(b"PK\x01\x02") && epub[c + 46..].starts_with(name.as_bytes())
            })
            .unwrap();
        epub[c + 16..c + 20].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        epub
    }

    /// Declare `name` 100 bytes long in both of its headers; the data and
    /// the CRC stay intact.
    fn understate_size(mut epub: Vec<u8>, name: &str) -> Vec<u8> {
        let i = local_header(&epub, name);
        epub[i + 22..i + 26].copy_from_slice(&100u32.to_le_bytes());
        let c = (0..epub.len() - 46)
            .find(|&c| {
                epub[c..].starts_with(b"PK\x01\x02") && epub[c + 46..].starts_with(name.as_bytes())
            })
            .unwrap();
        epub[c + 24..c + 28].copy_from_slice(&100u32.to_le_bytes());
        epub
    }

    /// zip 9 refuses an entry holding more than its header declares
    /// (zip-rs/zip2#1022); epubcheck and zip 8 read it whole. Under zip 9
    /// alone the package document was FATAL OPF-002 and the chapter's error
    /// went unreported.
    #[test]
    fn an_entry_longer_than_its_header_says_is_read_whole() {
        let body = long_body() + "<bogus/>";
        let clean = crate::validate_bytes(epub3_with(&body));
        assert!(
            !clean.messages.is_empty(),
            "the chapter must carry an error"
        );
        for name in ["OEBPS/content.opf", "OEBPS/ch1.xhtml"] {
            let report = crate::validate_bytes(understate_size(epub3_with(&body), name));
            assert_eq!(
                ids_of(&report),
                ids_of(&clean),
                "size understated on {name}"
            );
        }
    }

    fn ids_of(report: &crate::report::Report) -> Vec<&'static str> {
        report.messages.iter().map(|m| m.id).collect()
    }

    /// `epub3_minimal` with its end record (the last 22 bytes, no comment)
    /// changed by `edit`, then `tail` appended.
    fn with_end_record(edit: impl FnOnce(&mut [u8]), tail: &[u8]) -> Vec<u8> {
        let mut b = epub3_minimal();
        let end = b.len() - 22;
        assert_eq!(&b[end..end + 4], b"PK\x05\x06");
        edit(&mut b[end..]);
        b.extend_from_slice(tail);
        b
    }

    fn sorted_ids(bytes: Vec<u8>) -> Vec<&'static str> {
        let mut v = ids_of(&crate::validate_bytes(bytes));
        v.sort();
        v
    }

    /// Four archives where we and epubcheck 5.4.0 read a different container,
    /// each now read as epubcheck reads it (probe set `zip-divergence`,
    /// 2026-10-28). Before, the first and third were VALID, and the second
    /// and fourth drew a PKG-006 on a book whose first bytes are `mimetype`.
    #[test]
    fn a_damaged_zip_is_read_as_epubchecks_java_reader_reads_it() {
        assert!(sorted_ids(epub3_minimal()).is_empty());
        // A broken end record appended: Java takes it and refuses the
        // archive; zip passed over it to the good one.
        let bogus_end = [
            b"PK\x05\x06".as_slice(),
            &[0, 0, 0, 0, 9, 0, 9, 0],
            &999u32.to_le_bytes(),
            &99_999u32.to_le_bytes(),
            &[0, 0],
        ]
        .concat();
        assert_eq!(sorted_ids(with_end_record(|_| {}, &bogus_end)), ["PKG-008"]);
        // An end-record signature inside the comment: both readers take it,
        // so the directory is empty. `mimetype` is still the first entry.
        let mut fake = b"xxPK\x05\x06".to_vec();
        fake.extend([0; 18]);
        assert_eq!(
            sorted_ids(with_end_record(
                |e| e[20..22].copy_from_slice(&24u16.to_le_bytes()),
                &fake
            )),
            ["RSC-002"]
        );
        // Bytes before the first header: both readers skip them, but the
        // file does not start with a ZIP header.
        let mut junk = b"JUNKJUNKJUNKJUNK".to_vec();
        junk.extend(epub3_minimal());
        assert_eq!(sorted_ids(junk), ["PKG-004"]);
        // A central-directory offset 4 short: both readers list every
        // entry and read none, so container.xml is unreadable, not missing.
        assert_eq!(
            sorted_ids(with_end_record(
                |e| {
                    let off = u32::from_le_bytes(e[16..20].try_into().unwrap());
                    e[16..20].copy_from_slice(&(off - 4).to_le_bytes());
                },
                &[]
            )),
            ["PKG-008", "RSC-003"]
        );
    }

    /// What Java's reader accepts stays accepted: bytes padded after the end
    /// record (its comment no longer reaches the end, so Java checks the
    /// signatures instead) and an ordinary comment.
    #[test]
    fn an_end_record_java_accepts_is_no_finding() {
        assert!(sorted_ids(with_end_record(|_| {}, &[0; 100])).is_empty());
        assert!(
            sorted_ids(with_end_record(
                |e| e[20..22].copy_from_slice(&5u16.to_le_bytes()),
                b"hello"
            ))
            .is_empty()
        );
    }

    /// A body long enough that its deflate stream has bytes to corrupt.
    fn long_body() -> String {
        (0..60)
            .map(|i| format!("<p>Line {i} of the chapter.</p>"))
            .collect()
    }

    /// A chapter that cannot be inflated used to read as absent: it was not
    /// checked, nothing said so, and a book with errors in it was VALID.
    /// epubcheck 5.4.0 reports PKG-008 for it.
    #[test]
    fn a_chapter_that_cannot_be_read_is_pkg_008_not_skipped() {
        let body = long_body() + "<bogus/>";
        let report = crate::validate_bytes(corrupt_deflate(epub3_with(&body), "OEBPS/ch1.xhtml"));
        let m = report
            .messages
            .iter()
            .find(|m| m.id == crate::ids::PKG_008)
            .unwrap_or_else(|| panic!("expected PKG-008; got {:?}", ids_of(&report)));
        assert_eq!(m.severity, crate::report::Severity::Fatal);
        assert_eq!(m.location.as_deref(), Some("OEBPS/ch1.xhtml"));
        assert_eq!(m.params, vec!["OEBPS/ch1.xhtml".to_string()]);
    }

    /// epubcheck reads through Java's `ZipFile`, which does not check the
    /// CRC, so a wrong one alone draws nothing. Checking it here made a valid
    /// book FATAL (its package document "not found").
    #[test]
    fn a_wrong_crc_alone_changes_nothing() {
        let body = long_body() + "<bogus/>";
        let clean = crate::validate_bytes(epub3_with(&body));
        for name in [
            "OEBPS/content.opf",
            "OEBPS/ch1.xhtml",
            "META-INF/container.xml",
        ] {
            let report = crate::validate_bytes(wrong_crc(epub3_with(&body), name));
            assert_eq!(ids_of(&report), ids_of(&clean), "wrong CRC on {name}");
        }
    }

    /// `bytes` rewritten with its `mimetype` entry deflated, the rest copied
    /// as they are.
    fn deflate_mimetype(bytes: Vec<u8>) -> Vec<u8> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            for i in 0..archive.len() {
                let f = archive.by_index(i).unwrap();
                if f.name_raw() == b"mimetype" {
                    drop(f);
                    let deflated = zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated);
                    z.start_file("mimetype", deflated).unwrap();
                    z.write_all(b"application/epub+zip").unwrap();
                } else {
                    z.raw_copy_file(f).unwrap();
                }
            }
            z.finish().unwrap();
        }
        buf
    }

    /// EPUB 3.3 § 4.3.3 forbids a compressed `mimetype`. epubcheck compares
    /// only its inflated contents, so the book is valid there; here it is
    /// PKG-007, an error, with or without `--advisory` (the spec decides).
    #[test]
    fn a_compressed_mimetype_is_pkg_007() {
        let book = deflate_mimetype(epub3_with("<p>x</p>"));
        for advisory in [false, true] {
            let r = crate::validate_bytes_with_options(
                book.clone(),
                &crate::Options {
                    advisory,
                    ..Default::default()
                },
            );
            let found: Vec<_> = r
                .messages
                .iter()
                .map(|m| (m.id, m.severity, m.rule))
                .collect();
            assert_eq!(
                found,
                [(
                    crate::ids::PKG_007,
                    crate::report::Severity::Error,
                    Some("ocf.mimetype.not_stored_uncompressed")
                )]
            );
        }
        let stored = crate::validate_bytes_with_options(
            epub3_with("<p>x</p>"),
            &crate::Options {
                advisory: true,
                ..Default::default()
            },
        );
        assert!(stored.messages.is_empty(), "{:?}", stored.messages);
    }

    /// An unreadable package document exists, so "not found" (OPF-002) was
    /// false. epubcheck says PKG-008, then OPF-001 for the version it could
    /// not read.
    #[test]
    fn a_package_document_that_cannot_be_read_is_not_reported_missing() {
        let report = crate::validate_bytes(corrupt_deflate(
            epub3_with(&long_body()),
            "OEBPS/content.opf",
        ));
        let mut ids = ids_of(&report);
        ids.sort();
        assert_eq!(ids, vec![crate::ids::OPF_001, crate::ids::PKG_008]);
    }

    /// An unreadable container.xml used to end the run with no finding at
    /// all, so a book nothing had checked was VALID. epubcheck says PKG-008
    /// and RSC-003.
    #[test]
    fn a_container_that_cannot_be_read_is_not_a_valid_book() {
        let report = crate::validate_bytes(corrupt_deflate(
            epub3_with(&long_body()),
            "META-INF/container.xml",
        ));
        let mut ids = ids_of(&report);
        ids.sort();
        assert_eq!(ids, vec![crate::ids::PKG_008, crate::ids::RSC_003]);
    }

    /// `check_style_text` claims to report what `validate_bytes` reports
    /// about the same CSS in an inline `<style>`, less where its urls lead.
    /// This holds it to that: one book per sample, the findings in the
    /// chapter compared field by field, positions included, with
    /// `--advisory` off and on.
    ///
    /// Every sample starts with a line break, and `<style>` ends the first
    /// line of the chapter, so a line and column in the CSS are the same line
    /// and column in the document.
    #[test]
    fn check_style_text_reports_what_an_inline_style_draws() {
        // Where a url leads: asked of a book only.
        const BOOK_ONLY: &[&str] = &[
            "css.url.leaks_container_root",
            "css.url.missing_resource",
            "css.url.undeclared_resource",
            "css.font_face.leaks_container_root",
            "css.font_face.missing_target",
            "css.font_face.undeclared_target",
            "css.font_face.non_core_media_type",
            // A `file:` url draws these only from the document that holds it.
            "opf.content_document.remote_resource_restricted_context",
            "opf.content_document.property_used_undeclared",
        ];
        let book = |css: &str| {
            let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <dc:title>T</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
            let ch1 = format!(
                "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>C</title><style>{css}</style>\n\
                 </head><body><p>x</p></body></html>"
            );
            let mut buf = Vec::new();
            {
                let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
                z.start_file(
                    "mimetype",
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
                z.write_all(b"application/epub+zip").unwrap();
                let opts = zip::write::SimpleFileOptions::default();
                for (name, data) in [
                    (
                        "META-INF/container.xml",
                        r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                    ),
                    ("OEBPS/content.opf", opf),
                    (
                        "OEBPS/nav.xhtml",
                        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>T</title></head><body><nav epub:type="toc"><ol><li><a href="ch1.xhtml">C</a></li></ol></nav></body></html>"#,
                    ),
                    ("OEBPS/ch1.xhtml", ch1.as_str()),
                ] {
                    z.start_file(name, opts).unwrap();
                    z.write_all(data.as_bytes()).unwrap();
                }
                z.finish().unwrap();
            }
            buf
        };
        let key = |m: &crate::report::Message| {
            (
                m.id,
                m.severity,
                m.text.clone(),
                m.position,
                m.rule,
                m.params.clone(),
            )
        };
        let samples = [
            "\np { direction: rtl; unicode-bidi: embed }",
            "\np { position: fixed }",
            "\n. a { color: red }\np { color: red; }",
            "\np { color: red",
            "\n@font-face { }",
            "\n@font-face { font-family: X; src: local(X) }",
            "\n@font-face { font-family: X; src: url(missing.ttf) }",
            "\n@font-face { font-family: X; src: url() }",
            "\n@font-face { font-family: X; src: url(file:///f.ttf) }",
            "\np { background: url(file:///a.png) }",
            "\np { background: url(missing.png) }\np { background: url(../../up.png) }",
            "\np { background: url(a b.png) }",
            "\np { colr: red }\nfoo { color: red }\n#1a { color: red }",
            "\na:hovr { color: red }\n@medai screen { p { color: red } }",
            "\n@media (min-widht: 1px) { p { color: red } }",
            "\n@keyframes k { from { color: red !important } }",
            "\np { color: red }\n@import \"a.css\";",
            "\n@media screen { @import \"a.css\"; }",
            "\np { a { color: red } }",
            "\np { -epub-hyphens: auto; -webkit-hyphens: auto }",
            "\nspan.- { color: red }",
        ];
        // Counted, so the comparison cannot pass by comparing nothing, and
        // the list above cannot pass by excluding nothing.
        let (mut compared, mut excluded) = (0, 0);
        for advisory in [false, true] {
            let options = crate::Options {
                advisory,
                ..crate::Options::default()
            };
            for css in samples {
                let whole = crate::validate_bytes_with_options(book(css), &options);
                let mut expected: Vec<_> = whole
                    .messages
                    .iter()
                    .filter(|m| m.location.as_deref() == Some("OEBPS/ch1.xhtml"))
                    .filter(|m| !m.rule.is_some_and(|r| BOOK_ONLY.contains(&r)))
                    .map(key)
                    .collect();
                compared += expected.len();
                excluded += whole
                    .messages
                    .iter()
                    .filter(|m| m.rule.is_some_and(|r| BOOK_ONLY.contains(&r)))
                    .count();
                let alone = crate::check_style_text(css, "OEBPS/ch1.xhtml", &options);
                assert!(
                    alone
                        .messages
                        .iter()
                        .all(|m| m.location.as_deref() == Some("OEBPS/ch1.xhtml")),
                    "{css:?}: every finding is located at the label"
                );
                let mut got: Vec<_> = alone.messages.iter().map(key).collect();
                expected.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                got.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                assert_eq!(got, expected, "advisory {advisory}, {css:?}");
            }
        }
        assert!(compared >= 30, "only {compared} findings compared");
        assert!(excluded >= 4, "only {excluded} book-only findings excluded");
    }

    /// `style_text_urls` lists every url but a `@namespace` URI, with the
    /// value decoded as CSS reads it and the place its construct starts.
    #[test]
    fn style_text_urls_lists_what_the_text_refers_to() {
        let css = "@import \"a.css\";\n@namespace \"urn:x\";\n\
                   p { background: url(b\\26 c.png); }\n\
                   q { background-image: image-set(\"d.png\" 1x) }";
        let urls = crate::style_text_urls(css);
        let got: Vec<_> = urls
            .iter()
            .map(|u| (u.url.as_str(), u.position.line, u.position.column))
            .collect();
        assert_eq!(
            got,
            vec![("a.css", 1, 9), ("b&c.png", 3, 17), ("d.png", 4, 33)]
        );
        assert!(crate::style_text_urls("p { color: red }").is_empty());
    }

    /// `epub_version` picks the rules a stylesheet is checked by: `None`
    /// is EPUB 3, `"2"` is EPUB 2.
    #[test]
    fn check_style_text_takes_its_version_from_the_options() {
        // CSS-001 is EPUB 3 only, as in epubcheck.
        let css = "p { direction: rtl }";
        let ids = |v: Option<&str>| -> Vec<&str> {
            crate::check_style_text(
                css,
                "x.css",
                &crate::Options {
                    epub_version: v.map(String::from),
                    ..crate::Options::default()
                },
            )
            .messages
            .iter()
            .map(|m| m.id)
            .collect()
        };
        assert_eq!(ids(None), vec![crate::ids::CSS_001]);
        assert!(ids(Some("2")).is_empty(), "the version reaches the rules");
        assert_eq!(ids(None), ids(Some("3.0")));
    }
}
