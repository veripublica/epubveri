//! The opt-in accessibility check (`--accessibility`): what a book lacks for
//! accessibility, beside the EPUB check and apart from it.
//!
//! **It never touches the EPUB verdict, by construction.** [`check_bytes`]
//! opens the book itself and returns an [`Accessibility`], a type of its own;
//! no [`Report`] goes in or comes out. A consumer
//! counting EPUB errors cannot meet one of these.
//!
//! **It never says a book is accessible.** Most of WCAG needs a person, so an
//! empty [`findings`](Accessibility::findings) means that the few things
//! checked here were not found wrong, and [`manual`](Accessibility::manual)
//! lists what somebody still has to look at. What could not be read is in
//! [`not_checked`](Accessibility::not_checked), never passed over.
//!
//! What is checked:
//!
//! - the metadata EPUB Accessibility 1.1 asks for (§§ 2.2, 3.5.2, 3.5.3.1),
//!   and values its vocabulary says must not be set together;
//! - page navigation (§ 3.4.1.3.2): page break markers with no page list, or
//!   one that leaves some of them out;
//! - three WCAG 2.1 Level A faults a program can prove: an image with no text
//!   alternative (1.1.1, by its failure F65), a document with no title
//!   (2.4.2), and text whose language nothing states (3.1.1).
//!
//! A finding is true in every case it fires. Where a program cannot be sure,
//! the case is a question in the manual list instead.

use std::collections::{HashMap, HashSet};

use styloria::{Cascade, Match, Sheet};

use crate::Options;
use crate::htm::DtdShift;
use crate::ocf::{self, Ocf};
use crate::report::{LocationIndex, Position, Report};
use crate::xmlext::{NodeExt, NodePath, is_xml_blank, node_path, normalize_xml_space};

/// The standards the findings refer to, as the output names them.
pub const STANDARDS: &[&str] = &["EPUB Accessibility 1.1", "WCAG 2.1"];

const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const EPUB_NS: &str = "http://www.idpf.org/2007/ops";
const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

/// How binding the clause behind a finding is.
///
/// Not a [`Severity`](crate::report::Severity): these findings have no place
/// on that scale, and none of them moves the verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// EPUB Accessibility says MUST.
    Must,
    /// EPUB Accessibility says SHOULD.
    Should,
    /// A WCAG Level A success criterion.
    A,
    /// The schema.org accessibility vocabulary says "must not". It is a W3C
    /// Community Group report, not a W3C standard.
    Vocabulary,
}

impl Level {
    /// Every level, so a consumer can assert the set it knows about.
    pub const ALL: &'static [Level] = &[Level::Must, Level::Should, Level::A, Level::Vocabulary];

    /// The stable machine spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Must => "must",
            Level::Should => "should",
            Level::A => "A",
            Level::Vocabulary => "vocabulary",
        }
    }
}

/// One accessibility problem the check is sure of.
#[derive(Debug, Clone)]
pub struct Finding {
    /// `A11Y-nnn`. epubveri's own; epubcheck's `ACC-*` ids are not reused.
    pub id: &'static str,
    /// The stable sub-code, such as `a11y.image.no_text_alternative`.
    pub rule: &'static str,
    pub level: Level,
    /// The standard, its version and the clause or criterion.
    pub clause: &'static str,
    pub text: String,
    pub location: String,
    pub position: Option<Position>,
    /// The values interpolated into `text`, in order.
    pub params: Vec<String>,
    pub element_path: Option<NodePath>,
}

impl Finding {
    /// The finding as the `epubveri` CLI prints it, without a newline.
    pub fn render_human(&self) -> String {
        let at = match self.position {
            Some(p) => format!("{}:{}:{}", self.location, p.line, p.column),
            None => self.location.clone(),
        };
        format!("{}: {} ({}) [{at}]", self.id, self.text, self.clause)
    }
}

/// A place in the book a [`ManualPoint`] is about.
#[derive(Debug, Clone)]
pub struct Place {
    pub location: String,
    pub position: Option<Position>,
}

/// Something a person has to look at in this book. **Not a finding**: it says
/// that the question applies, not that anything is wrong.
#[derive(Debug, Clone)]
pub struct ManualPoint {
    /// A stable key a consumer can translate by.
    pub key: &'static str,
    /// The WCAG success criteria or the clause the question belongs to.
    pub criterion: &'static str,
    pub question: &'static str,
    /// The exact places, where the check knows them; empty for a question
    /// about the whole book.
    pub places: Vec<Place>,
}

/// A file the check did not look into, so nothing is said about it.
#[derive(Debug, Clone)]
pub struct NotChecked {
    pub location: Option<String>,
    pub reason: String,
}

/// What [`check_bytes`] found.
#[derive(Debug, Clone, Default)]
pub struct Accessibility {
    /// Whether any package document could be read. When `false` nothing was
    /// checked, and [`not_checked`](Self::not_checked) says why.
    pub checked: bool,
    pub findings: Vec<Finding>,
    pub manual: Vec<ManualPoint>,
    pub not_checked: Vec<NotChecked>,
}

impl Accessibility {
    /// The accessibility section of the human report, no trailing newline.
    pub fn render_human(&self) -> String {
        const NAME: &str = "Accessibility (EPUB Accessibility 1.1, WCAG 2.1 A/AA)";
        let mut out = if self.checked {
            format!(
                "{NAME}: {} problem(s) found; {} point(s) need a person",
                self.findings.len(),
                self.manual.len()
            )
        } else {
            format!("{NAME}: not checked")
        };
        for f in &self.findings {
            out.push_str("\n  ");
            out.push_str(&f.render_human());
        }
        for n in &self.not_checked {
            out.push_str("\n  not checked: ");
            if let Some(l) = &n.location {
                out.push_str(l);
                out.push_str(": ");
            }
            out.push_str(&n.reason);
        }
        if !self.manual.is_empty() {
            out.push_str("\n  For a person to check:");
            for m in &self.manual {
                out.push_str(&format!("\n  - {} ({})", m.question, m.criterion));
                for p in &m.places {
                    match p.position {
                        Some(at) => out
                            .push_str(&format!("\n      {}:{}:{}", p.location, at.line, at.column)),
                        None => out.push_str(&format!("\n      {}", p.location)),
                    }
                }
            }
        }
        out
    }

    fn skip(&mut self, location: Option<&str>, reason: impl Into<String>) {
        self.not_checked.push(NotChecked {
            location: location.map(String::from),
            reason: reason.into(),
        });
    }
}

/// Check a book's accessibility. Of `options` only `epub_version` counts: it
/// decides, as `-v` does, which of the two metadata forms the book is held to.
pub fn check_bytes(bytes: Vec<u8>, options: &Options) -> Accessibility {
    let source = ocf::Source::Memory(std::io::Cursor::new(bytes));
    check_source(source, options)
}

fn check_source(source: ocf::Source, options: &Options) -> Accessibility {
    let mut out = Accessibility::default();
    // The EPUB check reports what is wrong with the container; here it only
    // decides what can be read, so this report is dropped.
    let mut scratch = Report::new();
    let Some(mut ocf) = ocf::open_source(source, &mut scratch) else {
        out.skip(None, "the file is not a readable EPUB container");
        return out;
    };
    let mut packages = ocf::find_rootfiles(&mut ocf, &mut scratch);
    if packages.is_empty() {
        out.skip(None, "the container names no package document");
        return out;
    }
    // `None` when the package does not say and nobody asked for a version.
    let epub3 = |v: Option<String>| {
        let v = options.epub_version.clone().or(v)?;
        Some(v.starts_with('3'))
    };
    let first_is_3 = epub3(crate::peek_opf_version(&mut ocf, &packages[0])) == Some(true);
    ocf::check_encryption(&mut ocf, &packages, &mut scratch, Some(first_is_3));
    // Several package documents are renditions of one book in EPUB 3; in
    // EPUB 2 the first is the publication's (OCF 2.0.1 § 3.5.1).
    if !first_is_3 {
        packages.truncate(1);
    }

    let mut documents = Vec::new();
    let mut sheets = Vec::new();
    let mut seen = HashSet::new();
    let mut facts = Facts::default();
    let mut navs = HashSet::new();
    for path in &packages {
        let Some(bytes) = ocf.read_content(path) else {
            out.skip(Some(path), "the package document cannot be read");
            continue;
        };
        let text = crate::encoding::decode_xml(&bytes);
        let Ok(doc) = ocf::parse_xml(&text) else {
            out.skip(Some(path), "the package document is not well-formed XML");
            continue;
        };
        let _index = LocationIndex::scope(&text);
        out.checked = true;
        let is_3 = epub3(doc.root_element().attr_no_ns("version").map(String::from));
        check_metadata(&doc, path, is_3, &mut facts, &mut out.findings);

        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        let spine: HashSet<&str> = doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "itemref")
            .filter_map(|n| n.attr_no_ns("idref"))
            .map(crate::xmlext::trim_xml_space)
            .collect();
        for item in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
        {
            let (Some(href), Some(media)) =
                (item.attr_no_ns("href"), item.attr_no_ns("media-type"))
            else {
                continue;
            };
            if crate::url::is_absolute(href) {
                continue;
            }
            let target = crate::opf::nfc(&crate::opf::resolve(dir, href));
            if is_3 == Some(true) && has_token(item.attr_no_ns("properties"), "nav") {
                navs.insert(target.clone());
            }
            let list = match crate::xmlext::trim_xml_space(media) {
                "application/xhtml+xml" => &mut documents,
                "text/css" | "text/x-oeb1-css" => &mut sheets,
                // Part of the reading order, so silence would read as a pass.
                other => {
                    let read = item
                        .attr_no_ns("id")
                        .is_some_and(|id| spine.contains(crate::xmlext::trim_xml_space(id)));
                    if read && seen.insert(target.clone()) {
                        out.skip(
                            Some(&target),
                            format!(
                                "it is in the reading order as \"{other}\", and only \
                                 application/xhtml+xml documents are checked"
                            ),
                        );
                    }
                    continue;
                }
            };
            if seen.insert(target.clone()) {
                list.push((target, is_3 == Some(true)));
            }
        }
    }

    let css: Vec<String> = sheets
        .iter()
        .filter_map(|(p, _)| read_entry(&mut ocf, p))
        .map(|b| crate::css::decode_bytes(&b))
        .collect();
    let parsed = parse_all(&css);
    let mut hiding = Hiding {
        shared: cascade(&parsed),
        bytes: css.iter().map(|c| c.len() as u64).sum(),
        budget: HIDING_BUDGET,
    };
    facts.css_colors = css.iter().any(|c| sets_colors(c));
    for (path, is_epub3) in &documents {
        let (findings, images) = (out.findings.len(), facts.unclear_images.len());
        let shift = check_document(&mut ocf, path, *is_epub3, &mut hiding, &mut facts, &mut out);
        if let Some(shift) = shift {
            let found = out.findings[findings..].iter_mut();
            let asked = facts.unclear_images[images..].iter_mut();
            found
                .filter_map(|f| f.position.as_mut())
                .chain(asked.filter_map(|p| p.position.as_mut()))
                .for_each(|p| shift.undo(p));
        }
    }
    // A page list nobody could read is not a missing one.
    let unread = out
        .not_checked
        .iter()
        .any(|n| n.location.as_ref().is_some_and(|l| navs.contains(l)));
    if !unread {
        facts.unclear_pages = std::mem::take(&mut facts.pages).check(&mut out.findings);
    }
    if out.checked {
        out.manual = facts.manual_points();
    }
    out
}

/// Check a book on disk; see [`check_bytes`].
pub fn check_path(path: &std::path::Path, options: &Options) -> std::io::Result<Accessibility> {
    let source = ocf::Source::open(path)?;
    let watch = source.watch();
    let out = check_source(source, options);
    if let Some(watch) = watch {
        watch.finish()?;
    }
    Ok(out)
}

/// The CLI's `-i <DIR>`; see [`crate::validate_unpacked`].
#[doc(hidden)]
pub fn check_unpacked(
    root: &std::path::Path,
    options: &Options,
    ignore_undeclared: bool,
) -> std::io::Result<Accessibility> {
    let source = ocf::Source::open_directory(root, crate::undeclared(ignore_undeclared))?;
    let watch = source.watch();
    let out = check_source(source, options);
    if let Some(watch) = watch {
        watch.finish()?;
    }
    Ok(out)
}

/// An entry by its NFC-normalized path, whichever form the zip holds.
fn read_entry(ocf: &mut Ocf, path: &str) -> Option<std::sync::Arc<Vec<u8>>> {
    if ocf.has(path) {
        return ocf.read_content(path);
    }
    let name = ocf.names.iter().find(|n| crate::opf::nfc(n) == path)?;
    let name = name.clone();
    ocf.read_content(&name)
}

/// Whether CSS says anything about colour, for the question on contrast.
fn sets_colors(css: &str) -> bool {
    let css = css.to_ascii_lowercase();
    css.contains("color") || css.contains("background")
}

// --- metadata -------------------------------------------------------------

/// The vocabularies behind the three prefixes EPUB reserves.
const SCHEMA: &str = "schema";
const DCTERMS: &str = "dcterms";
const A11Y: &str = "a11y";

fn reserved_vocabulary(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        SCHEMA => "http://schema.org/",
        DCTERMS => "http://purl.org/dc/terms/",
        A11Y => "http://www.idpf.org/epub/vocab/package/a11y/#",
        _ => return None,
    })
}

/// One `meta` of the package metadata, its property spelled with the
/// reserved prefix whatever prefix the package gave it.
struct Meta<'a, 'input> {
    property: String,
    value: String,
    refines: bool,
    node: roxmltree::Node<'a, 'input>,
}

/// The properties as EPUB 3 writes them (`<meta property="…">value</meta>`).
fn epub3_metas<'a, 'input>(
    metadata: roxmltree::Node<'a, 'input>,
    prefixes: &[(String, String)],
) -> Vec<Meta<'a, 'input>> {
    let canonical = |property: &str| -> Option<String> {
        let (prefix, name) = property.split_once(':')?;
        let uri = match prefixes.iter().find(|(p, _)| p == prefix) {
            Some((_, uri)) => uri.as_str(),
            None => reserved_vocabulary(prefix)?,
        };
        let uri = if uri == "https://schema.org/" {
            "http://schema.org/"
        } else {
            uri
        };
        [SCHEMA, DCTERMS, A11Y]
            .into_iter()
            .find(|p| reserved_vocabulary(p) == Some(uri))
            .map(|p| format!("{p}:{name}"))
    };
    metas(metadata)
        .filter_map(|node| {
            let property = canonical(crate::xmlext::trim_xml_space(node.attr_no_ns("property")?))?;
            let value: String = node
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            let value = normalize_xml_space(&value);
            (!value.is_empty()).then(|| Meta {
                property,
                value,
                refines: node.has_attr_no_ns("refines"),
                node,
            })
        })
        .collect()
}

/// The properties as EPUB 2 writes them (`<meta name="…" content="…"/>`),
/// where a prefix is part of the name and nothing declares it.
fn epub2_metas<'a, 'input>(metadata: roxmltree::Node<'a, 'input>) -> Vec<Meta<'a, 'input>> {
    metas(metadata)
        .filter_map(|node| {
            let value = normalize_xml_space(node.attr_no_ns("content")?);
            (!value.is_empty()).then_some(Meta {
                property: crate::xmlext::trim_xml_space(node.attr_no_ns("name")?).to_string(),
                value,
                refines: false,
                node,
            })
        })
        .collect()
}

fn metas<'a, 'input>(
    metadata: roxmltree::Node<'a, 'input>,
) -> impl Iterator<Item = roxmltree::Node<'a, 'input>> {
    metadata
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
}

fn check_metadata(
    doc: &roxmltree::Document,
    path: &str,
    epub3: Option<bool>,
    facts: &mut Facts,
    findings: &mut Vec<Finding>,
) {
    let root = doc.root_element();
    // The package's own metadata: a `collection` has one too, about itself.
    let metadata = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata");
    let anchor = metadata.unwrap_or(root);
    let prefixes = root
        .attr_no_ns("prefix")
        .map(crate::opf::prefix_mappings)
        .unwrap_or_default();
    let (new, old) = match metadata {
        Some(m) => (epub3_metas(m, &prefixes), epub2_metas(m)),
        None => (Vec::new(), Vec::new()),
    };
    // With no version, neither form can be called the wrong one.
    let (own, other) = match epub3 {
        Some(true) => (new, old),
        Some(false) => (old, new),
        None => (new.into_iter().chain(old).collect(), Vec::new()),
    };
    let has = |list: &[Meta], property: &str, refined: bool| {
        list.iter()
            .any(|m| m.property == property && (refined || !m.refines))
    };
    // A property written only in the other version's form is missing: an EPUB
    // 3 reading system does not use `meta name` (EPUB 3.3 § 5.9.2), and EPUB 2
    // has no `property` attribute. The author has to be told which it is.
    let only_other_form = |property: &str| {
        if !has(&other, property, true) {
            ""
        } else if epub3 == Some(true) {
            "; it is there only in the EPUB 2 form (<meta name=\"…\" content=\"…\"/>), which \
             EPUB 3 reading systems do not use"
        } else {
            "; it is there only in the EPUB 3 form (<meta property=\"…\">), which EPUB 2 does \
             not have"
        }
    };

    for (id, rule, property, level) in [
        (
            "A11Y-001",
            "a11y.metadata.access_mode_missing",
            "schema:accessMode",
            Level::Must,
        ),
        (
            "A11Y-002",
            "a11y.metadata.accessibility_feature_missing",
            "schema:accessibilityFeature",
            Level::Must,
        ),
        (
            "A11Y-003",
            "a11y.metadata.accessibility_hazard_missing",
            "schema:accessibilityHazard",
            Level::Must,
        ),
        (
            "A11Y-004",
            "a11y.metadata.accessibility_summary_missing",
            "schema:accessibilitySummary",
            Level::Should,
        ),
        (
            "A11Y-005",
            "a11y.metadata.access_mode_sufficient_missing",
            "schema:accessModeSufficient",
            Level::Should,
        ),
    ] {
        if has(&own, property, false) {
            facts.metadata = true;
            continue;
        }
        let verb = if level == Level::Must {
            "required"
        } else {
            "recommended"
        };
        findings.push(at_node(
            anchor,
            path,
            id,
            rule,
            level,
            "EPUB Accessibility 1.1 § 2.2",
            format!(
                "the package metadata has no {property}, which is {verb}{}",
                only_other_form(property)
            ),
            vec![property.to_string()],
        ));
    }

    facts.says_mathml |= own.iter().any(|m| {
        m.property == "schema:accessibilityFeature"
            && !m.refines
            && matches!(m.value.as_str(), "MathML" | "MathML-chemistry")
    });

    let mut claimed = false;
    for m in own.iter().filter(|m| m.property == "dcterms:conformsTo") {
        if !begins_with_epub_accessibility(&m.value) {
            continue;
        }
        if is_conformance_claim(&m.value) {
            claimed = true;
            continue;
        }
        findings.push(at_node(
            m.node,
            path,
            "A11Y-006",
            "a11y.conformance.malformed_claim",
            Level::Must,
            "EPUB Accessibility 1.1 § 3.5.2",
            format!(
                "the conformance claim '{}' does not match the required pattern, \
                 such as 'EPUB Accessibility 1.1 - WCAG 2.1 Level AA', in case and spacing",
                m.value
            ),
            vec![m.value.clone()],
        ));
    }
    if claimed && !has(&own, "a11y:certifiedBy", true) {
        findings.push(at_node(
            anchor,
            path,
            "A11Y-007",
            "a11y.conformance.evaluator_missing",
            Level::Must,
            "EPUB Accessibility 1.1 § 3.5.3.1",
            format!(
                "the package claims conformance to EPUB Accessibility and has no \
                 a11y:certifiedBy naming who evaluated it{}",
                only_other_form("a11y:certifiedBy")
            ),
            vec!["a11y:certifiedBy".to_string()],
        ));
    }

    for (property, clause, clash) in [
        (
            "schema:accessibilityFeature",
            "schema.org accessibility vocabulary § 4.2",
            features_clash as fn(&str, &str) -> bool,
        ),
        (
            "schema:accessibilityHazard",
            "schema.org accessibility vocabulary § 5.2",
            hazards_clash,
        ),
    ] {
        let mut values: Vec<&Meta> = Vec::new();
        for m in own.iter().filter(|m| m.property == property && !m.refines) {
            if !values.iter().any(|v| v.value == m.value) {
                values.push(m);
            }
        }
        // The first value that clashes with an earlier one, and the earliest
        // it clashes with: one finding per property, on the later `meta`.
        let pair = values.iter().enumerate().find_map(|(i, later)| {
            values[..i]
                .iter()
                .find(|earlier| clash(&earlier.value, &later.value))
                .map(|earlier| (*earlier, *later))
        });
        if let Some((earlier, later)) = pair {
            findings.push(at_node(
                later.node,
                path,
                "A11Y-008",
                "a11y.metadata.contradicting_values",
                Level::Vocabulary,
                clause,
                format!(
                    "{property} is set to both '{}' and '{}', which must not be set together",
                    earlier.value, later.value
                ),
                vec![
                    property.to_string(),
                    earlier.value.clone(),
                    later.value.clone(),
                ],
            ));
        }
    }
}

/// `none` and `unknown` "must not be set with any other feature value".
fn features_clash(a: &str, b: &str) -> bool {
    a != b && [a, b].iter().any(|v| matches!(*v, "none" | "unknown"))
}

/// The "must not be set" pairs of the hazard terms. `none` beside a `no…Hazard`
/// and `unknown` beside an `unknown…Hazard` are "should not" and stay out.
fn hazards_clash(a: &str, b: &str) -> bool {
    #[derive(PartialEq, Clone, Copy)]
    enum Says {
        Hazard,
        No,
        Unknown,
    }
    fn term(v: &str) -> Option<(&'static str, Says)> {
        Some(match v {
            "none" => ("all", Says::No),
            "unknown" => ("all", Says::Unknown),
            "flashing" => ("flashing", Says::Hazard),
            "noFlashingHazard" => ("flashing", Says::No),
            "unknownFlashingHazard" => ("flashing", Says::Unknown),
            "motionSimulation" => ("motion", Says::Hazard),
            "noMotionSimulationHazard" => ("motion", Says::No),
            "unknownMotionSimulationHazard" => ("motion", Says::Unknown),
            "sound" => ("sound", Says::Hazard),
            "noSoundHazard" => ("sound", Says::No),
            "unknownSoundHazard" => ("sound", Says::Unknown),
            _ => return None,
        })
    }
    let (Some((about_a, a)), Some((about_b, b))) = (term(a), term(b)) else {
        return false;
    };
    a != b && (about_a == about_b || about_a == "all" || about_b == "all")
}

const CLAIM: &str = "EPUB Accessibility";

fn begins_with_epub_accessibility(value: &str) -> bool {
    value
        .get(..CLAIM.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(CLAIM))
}

/// "EPUB Accessibility A11Y-VER - WCAG WCAG-VER Level WCAG-LVL", "both in
/// case and spacing", the versions at least 1.1 and 2.0. WCAG 3 is to rename
/// the levels (the section's own note), so from 3 on any one word passes.
fn is_conformance_claim(value: &str) -> bool {
    let words: Vec<&str> = value.split(' ').collect();
    let [
        "EPUB",
        "Accessibility",
        a11y,
        "-",
        "WCAG",
        wcag,
        "Level",
        level,
    ] = words[..]
    else {
        return false;
    };
    let (Some(a11y), Some(wcag)) = (version(a11y), version(wcag)) else {
        return false;
    };
    a11y >= (1, 1) && wcag >= (2, 0) && (wcag.0 >= 3 || matches!(level, "A" | "AA" | "AAA"))
}

fn version(v: &str) -> Option<(u32, u32)> {
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten()
    };
    let (major, minor) = v.split_once('.')?;
    Some((number(major)?, number(minor)?))
}

// --- content documents ----------------------------------------------------

/// The page break markers of the EPUB 3 documents and the links of the page
/// list. EPUB 2 has no markup for a page break (EPUB Accessibility Techniques
/// 1.1 § 5.1.1), so its documents add nothing here.
#[derive(Default)]
struct Pages {
    documents: Vec<PageBreaks>,
    /// The fragments a page list links in each document, "" for a link to the
    /// document itself; `None` with no list.
    links: Option<HashMap<String, HashSet<String>>>,
    /// A `base` changes where the links lead, which is not followed.
    rebased: bool,
}

/// The markers of one document. A *stretch* is what lies between two pieces
/// of content: a link to anything in it brings a reader to the same place.
struct PageBreaks {
    path: String,
    markers: Vec<Marker>,
    /// What a link can name in the stretches that hold a marker.
    names: Vec<(u32, String)>,
}

struct Marker {
    id: Option<String>,
    stretch: u32,
    position: Position,
}

impl Pages {
    /// Adds what is certain to `findings`, and returns the markers whose place
    /// the page list links without naming them: whether that is a link "to
    /// the marker" is for a person.
    fn check(self, findings: &mut Vec<Finding>) -> Vec<Place> {
        let total: usize = self.documents.iter().map(|d| d.markers.len()).sum();
        let Some(first) = self.documents.first() else {
            return Vec::new();
        };
        let mut add = |id, rule, path: &str, marker: &Marker, text, params| {
            findings.push(Finding {
                id,
                rule,
                level: Level::Must,
                clause: "EPUB Accessibility 1.1 § 3.4.1.3.2",
                text,
                location: path.to_string(),
                position: Some(marker.position),
                params,
                element_path: None,
            });
        };
        let Some(links) = self.links else {
            add(
                "A11Y-009",
                "a11y.pages.list_missing",
                &first.path,
                &first.markers[0],
                format!(
                    "the book has {total} page break marker(s) and no page list \
                     (<nav epub:type=\"page-list\">), which is required beside them. This is \
                     the first marker"
                ),
                vec![total.to_string()],
            );
            return Vec::new();
        };
        if self.rebased {
            return Vec::new();
        }
        let mut unclear = Vec::new();
        let mut left_out = 0usize;
        let mut first_left_out = None;
        for d in &self.documents {
            let none = HashSet::new();
            let to = links.get(&d.path).unwrap_or(&none);
            // An EPUB CFI or a text fragment leads to a place not worked out.
            let elsewhere = to
                .iter()
                .any(|f| f.starts_with("epubcfi(") || f.contains(":~:"));
            let mut reached: HashSet<u32> = d
                .names
                .iter()
                .filter(|(_, name)| to.contains(name))
                .map(|(stretch, _)| *stretch)
                .collect();
            if to.contains("") {
                reached.insert(0);
            }
            for m in &d.markers {
                if m.id.as_deref().is_some_and(|id| to.contains(id)) {
                    continue;
                }
                if elsewhere || reached.contains(&m.stretch) {
                    unclear.push(Place {
                        location: d.path.clone(),
                        position: Some(m.position),
                    });
                } else {
                    left_out += 1;
                    first_left_out.get_or_insert((d, m));
                }
            }
        }
        if let Some((d, m)) = first_left_out {
            let why = if m.id.is_none() {
                ", which has no id for a link to name"
            } else {
                ""
            };
            add(
                "A11Y-010",
                "a11y.pages.marker_not_in_list",
                &d.path,
                m,
                format!(
                    "the page list has no link to {left_out} of the {total} page break \
                     marker(s), and must link them all. This is the first one{why}"
                ),
                vec![left_out.to_string(), total.to_string()],
            );
        }
        unclear
    }
}

/// Whether a space-separated attribute value holds a token.
fn has_token(value: Option<&str>, token: &str) -> bool {
    value.is_some_and(|v| v.split_ascii_whitespace().any(|t| t == token))
}

fn has_epub_type(n: &roxmltree::Node, token: &str) -> bool {
    has_token(n.attribute((EPUB_NS, "type")), token)
}

/// The role that applies: ARIA takes the first of the listed ones.
fn has_role(n: &roxmltree::Node, role: &str) -> bool {
    n.attr_no_ns("role")
        .and_then(|r| r.split_ascii_whitespace().next())
        .is_some_and(|r| r.eq_ignore_ascii_case(role))
}

/// The links of a page list in this document, if it has one.
fn read_page_list(root: roxmltree::Node, path: &str, pages: &mut Pages) {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    // One inside another is read with it, so each link is met once.
    let mut end = 0;
    for nav in root.descendants().filter(|n| {
        is_html(n, "nav") && (has_epub_type(n, "page-list") || has_role(n, "doc-pagelist"))
    }) {
        if nav.range().start < end {
            continue;
        }
        if end == 0 {
            pages.rebased |= root
                .descendants()
                .any(|n| is_html(&n, "base") && n.has_attr_no_ns("href"));
        }
        end = nav.range().end;
        let links = pages.links.get_or_insert_default();
        for href in nav
            .descendants()
            .filter(|n| is_html(n, "a"))
            .filter_map(|n| n.attr_no_ns("href"))
        {
            if crate::url::is_absolute(href) {
                continue;
            }
            let href = crate::url::trim_url(href);
            let (file, fragment) = href.split_once('#').unwrap_or((href, ""));
            let target = if file.is_empty() {
                path.to_string()
            } else {
                crate::opf::nfc(&crate::opf::resolve(dir, file))
            };
            links
                .entry(target)
                .or_default()
                .insert(crate::opf::percent_decode(fragment));
        }
    }
}

/// What the content documents hold, for choosing the manual questions.
#[derive(Default)]
struct Facts {
    metadata: bool,
    /// The metadata says there is MathML, and a content document has some.
    says_mathml: bool,
    mathml: bool,
    alt_text: bool,
    alt_empty: bool,
    unclear_images: Vec<Place>,
    pages: Pages,
    unclear_pages: Vec<Place>,
    images: bool,
    audio_video: bool,
    text: bool,
    css_colors: bool,
    interactive: bool,
    titles: bool,
    links: bool,
}

impl Facts {
    fn manual_points(self) -> Vec<ManualPoint> {
        let whole = |applies, key, criterion, question| {
            (
                applies,
                ManualPoint {
                    key,
                    criterion,
                    question,
                    places: Vec::new(),
                },
            )
        };
        let mut unclear = whole(
            !self.unclear_images.is_empty(),
            "image_unclear",
            "WCAG 2.1, 1.1.1",
            "These images have no alt and may be hidden, or are described only by a \
             figcaption. Does a reader who cannot see them miss anything?",
        );
        unclear.1.places = self.unclear_images;
        let mut pages = whole(
            !self.unclear_pages.is_empty(),
            "page_link_unclear",
            "EPUB Accessibility 1.1 § 3.4.1.3.2",
            "The page list links the place of these page break markers and not the markers. \
             Does each link lead to its page?",
        );
        pages.1.places = self.unclear_pages;
        [
            whole(
                self.alt_text,
                "alt_quality",
                "WCAG 2.1, 1.1.1",
                "Does each alt text say what its image is for?",
            ),
            whole(
                self.alt_empty,
                "alt_empty",
                "WCAG 2.1, 1.1.1",
                "Are the images with an empty alt really decoration?",
            ),
            unclear,
            whole(
                self.audio_video,
                "audio_video",
                "WCAG 2.1, 1.2.1 to 1.2.5",
                "Do audio and video have captions, a transcript or a description?",
            ),
            whole(
                self.text,
                "structure",
                "WCAG 2.1, 1.3.1",
                "Are headings, lists and tables marked up as what they are?",
            ),
            whole(
                self.text,
                "reading_order",
                "WCAG 2.1, 1.3.2",
                "Does the reading order make sense, in each file and in the spine?",
            ),
            whole(
                self.css_colors,
                "color",
                "WCAG 2.1, 1.4.1 and 1.4.3",
                "Is colour never the only sign, and is the contrast high enough?",
            ),
            whole(
                self.images,
                "images_of_text",
                "WCAG 2.1, 1.4.5",
                "Is any text there only as an image?",
            ),
            whole(
                self.interactive,
                "interactive",
                "WCAG 2.1, 2.1.1 and 4.1.2",
                "Does everything work with the keyboard, and does each control have a name?",
            ),
            whole(
                self.titles,
                "title_quality",
                "WCAG 2.1, 2.4.2",
                "Does each document title say what the document is?",
            ),
            whole(
                self.links,
                "link_purpose",
                "WCAG 2.1, 2.4.4",
                "Is the purpose of each link clear from its text or context?",
            ),
            whole(
                self.text,
                "language_of_parts",
                "WCAG 2.1, 3.1.2",
                "Are passages in another language marked with their language?",
            ),
            whole(
                self.metadata,
                "metadata_true",
                "EPUB Accessibility 1.1 § 2.2",
                "Is what the accessibility metadata says true of this book?",
            ),
            whole(
                self.says_mathml && !self.mathml,
                "mathml_claimed",
                "EPUB Accessibility 1.1 § 2.2",
                "The metadata says that formulas are in MathML, and no content document has a \
                 math element. Is there MathML in the book?",
            ),
            pages,
        ]
        .into_iter()
        .filter_map(|(applies, point)| applies.then_some(point))
        .collect()
    }
}

/// What an element's ancestors say about it, and it about its descendants.
#[derive(Clone, Copy, Default)]
struct Inherited {
    /// It or an ancestor states a language.
    language: bool,
    /// Nobody meets it, or assistive technology is told to pass over it:
    /// `aria-hidden="true"`, a `template`, a script.
    absent: bool,
    /// It may not be presented: `hidden`, which CSS can override, or the
    /// fallback content of something else.
    unsure: bool,
    /// Inside a `template` or a script, which is no content.
    inert: bool,
    /// In a page break marker, whose text is the page number.
    marker: bool,
    /// Inside MathML, where letters are symbols.
    math: bool,
    /// The nearest `figure`, and whether this is in a `figcaption` of it.
    figure: Option<roxmltree::NodeId>,
    caption: bool,
    /// The nearest `label`.
    label: Option<roxmltree::NodeId>,
}

/// What a `figure` holds, gathered in the one pass over the document.
#[derive(Clone, Copy, Default)]
struct Figure {
    caption_text: bool,
    other_text: bool,
    /// Images and other media outside the caption.
    media: usize,
}

impl Figure {
    /// Whether the caption is the accessible name of an image in it: it has
    /// text, and the figure holds nothing else (HTML-AAM § 4.1.10). Read
    /// generously, since a "yes" turns a finding into a question: markup that
    /// adds nothing to read or see does not count as something else.
    fn caption_names(self, image_in_caption: bool) -> bool {
        self.caption_text && !self.other_text && self.media <= usize::from(!image_in_caption)
    }
}

fn is_html(n: &roxmltree::Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(XHTML_NS)
}

/// Text a language could be stated for: a page number or an ornament has none.
fn has_letters(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
}

/// What it returns is for the caller to undo in the positions it recorded.
fn check_document(
    ocf: &mut Ocf,
    path: &str,
    is_epub3: bool,
    hiding: &mut Hiding,
    facts: &mut Facts,
    out: &mut Accessibility,
) -> Option<DtdShift> {
    let Some(bytes) = read_entry(ocf, path) else {
        out.skip(
            Some(path),
            "the document is missing, encrypted or unreadable",
        );
        return None;
    };
    // `&nbsp;` in an EPUB 2 document with an XHTML DOCTYPE, as the EPUB check
    // reads it (issue #161).
    let (text, shift) =
        crate::htm::with_dtd_entities(crate::encoding::decode_xml(&bytes), is_epub3);
    let doc = match ocf::parse_xml(&text) {
        Ok(d) => d,
        Err(_) => {
            out.skip(Some(path), "the document is not well-formed XML");
            return None;
        }
    };
    let root = doc.root_element();
    if !is_html(&root, "html") {
        out.skip(
            Some(path),
            "the document's root is not an XHTML html element",
        );
        return None;
    }
    let _index = LocationIndex::scope(&text);

    check_title(root, path, facts, &mut out.findings);
    if is_epub3 {
        read_page_list(root, path, &mut facts.pages);
    }

    // One pass in document order, each node's state made from its parent's,
    // so neither depth nor the number of images is multiplied by the other.
    let mut state: HashMap<roxmltree::NodeId, Inherited> = HashMap::new();
    // HTML gives a page with no `lang` the language of this `meta`, so the
    // language can be programmatically determined.
    let pragma = doc.descendants().any(|n| {
        is_html(&n, "meta")
            && n.attr_no_ns("http-equiv")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("content-language"))
            && n.attr_no_ns("content")
                .is_some_and(|v| !v.trim().is_empty() && !v.contains(','))
    });
    let ids: HashSet<&str> = doc
        .descendants()
        .filter_map(|n| n.attr_no_ns("id"))
        .collect();
    let mut unstated: Option<roxmltree::Node> = None;
    let mut missing: Vec<roxmltree::Node> = Vec::new();
    let mut in_body = false;
    let mut figures: HashMap<roxmltree::NodeId, Figure> = HashMap::new();
    let mut named_labels: HashSet<roxmltree::NodeId> = HashSet::new();
    let mut stretch = 0u32;
    let mut markers: Vec<Marker> = Vec::new();
    let mut names: Vec<(u32, &str)> = Vec::new();
    for n in root.descendants() {
        let parent = n
            .parent()
            .and_then(|p| state.get(&p.id()))
            .copied()
            .unwrap_or_default();
        if n.is_text() {
            let t = n.text().unwrap_or("");
            if !is_xml_blank(t) {
                stretch += u32::from(in_body && !parent.marker);
                named_labels.extend(parent.label);
                if let Some(f) = parent.figure {
                    let f = figures.entry(f).or_default();
                    if parent.caption {
                        f.caption_text = true;
                    } else {
                        f.other_text = true;
                    }
                }
            }
            if in_body && !parent.absent && !parent.unsure && !parent.math && has_letters(t) {
                facts.text = true;
                if unstated.is_none() && !parent.language && !pragma {
                    unstated = n.parent();
                }
            }
            continue;
        }
        if !n.is_element() {
            continue;
        }
        let mut s = parent;
        let language = n
            .attribute((XML_NS, "lang"))
            .or_else(|| n.attr_no_ns("lang"));
        // An empty value on the root says that the language is not known,
        // which states nothing; deeper down it is how a passage in no
        // language is marked.
        s.language |= language.is_some_and(|l| n != root || !is_xml_blank(l));
        s.absent |= n
            .attr_no_ns("aria-hidden")
            .is_some_and(|v| v.trim() == "true");
        s.unsure |= n.has_attr_no_ns("hidden");
        s.math |= n.tag_name().namespace() == Some(MATHML_NS);
        facts.mathml |= s.math;
        let named = |a| n.attr_no_ns(a).is_some_and(|v| !is_xml_blank(v));
        if is_html(&n, "label") {
            s.label = Some(n.id());
        }
        if ["alt", "aria-label", "aria-labelledby"]
            .into_iter()
            .any(named)
        {
            named_labels.extend(s.label);
        }
        if let Some(f) = s.figure
            && !s.caption
            && MEDIA.contains(&n.tag_name().name())
        {
            figures.entry(f).or_default().media += 1;
        }
        if is_html(&n, "figure") {
            s.figure = Some(n.id());
            s.caption = false;
        } else if is_html(&n, "figcaption") && n.parent().map(|p| p.id()) == s.figure {
            s.caption = true;
        }
        if n.tag_name().namespace() == Some(XHTML_NS) {
            match n.tag_name().name() {
                "body" => in_body = true,
                "template" | "style" => {
                    s.absent = true;
                    s.inert = true;
                }
                "script" => {
                    s.absent = true;
                    s.inert = true;
                    facts.interactive = true;
                }
                "noscript" | "object" | "canvas" | "iframe" => s.unsure = true,
                "audio" | "video" => {
                    s.unsure = true;
                    facts.audio_video = true;
                }
                "button" | "select" | "textarea" => facts.interactive = true,
                "a" if n.has_attr_no_ns("href") => facts.links = true,
                "input" => facts.interactive = true,
                _ => {}
            }
            if !s.absent && needs_alternative(&n) {
                facts.images = true;
                // An `alt` is read aloud, so it is text with a language too.
                if in_body
                    && !s.unsure
                    && !s.language
                    && !pragma
                    && unstated.is_none()
                    && n.attr_no_ns("alt").is_some_and(has_letters)
                {
                    unstated = Some(n);
                }
                match n.attr_no_ns("alt") {
                    Some(alt) if is_xml_blank(alt) => facts.alt_empty = true,
                    Some(_) => facts.alt_text = true,
                    // An `aria-labelledby` has to name an element (F65). F65
                    // asks only whether the others are present, but a blank
                    // one gives no name (accname-1.2, AriaLabel).
                    None if named("aria-label")
                        || named("title")
                        || n.attr_no_ns("aria-labelledby")
                            .is_some_and(|v| v.split_whitespace().any(|id| ids.contains(id))) =>
                    {
                        facts.alt_text = true
                    }
                    None => missing.push(n),
                }
            }
        } else if n.tag_name().name() == "svg" {
            facts.images = true;
        }
        if is_epub3 {
            stretch += u32::from(in_body && MEDIA.contains(&n.tag_name().name()));
            let id = n.attr_no_ns("id");
            names.extend(id.map(|id| (stretch, id)));
            if is_html(&n, "a") {
                names.extend(n.attr_no_ns("name").map(|name| (stretch, name)));
            }
            if has_epub_type(&n, "pagebreak") || has_role(&n, "doc-pagebreak") {
                s.marker = true;
                // `aria-hidden` does not take the page away; `hidden` may.
                if !s.inert && !s.unsure {
                    markers.push(Marker {
                        id: id.map(String::from),
                        stretch,
                        position: Position::of(n),
                    });
                }
            }
        }
        state.insert(n.id(), s);
    }

    if !markers.is_empty() {
        let held: HashSet<u32> = markers.iter().map(|m| m.stretch).collect();
        facts.pages.documents.push(PageBreaks {
            path: path.to_string(),
            markers,
            names: names
                .into_iter()
                .filter(|(stretch, _)| held.contains(stretch))
                .map(|(stretch, name)| (stretch, name.to_string()))
                .collect(),
        });
    }

    if let Some(n) = unstated {
        out.findings.push(at_node(
            n,
            path,
            "A11Y-103",
            "a11y.document.language_missing",
            Level::A,
            "WCAG 2.1, 3.1.1",
            {
                let this = if n.has_attr_no_ns("alt") {
                    "alt text"
                } else {
                    "text"
                };
                // HTML reads `xml:lang` before `lang`, an empty one too.
                let overridden = root
                    .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                    .filter(|v| is_xml_blank(v))
                    .and(root.attr_no_ns("lang"))
                    .filter(|v| !is_xml_blank(v));
                match overridden {
                    Some(lang) => format!(
                        "the language of this {this} is not stated: the root element's empty \
                         xml:lang means \"unknown\" and takes precedence over its lang=\"{lang}\". \
                         Reported once per document"
                    ),
                    None => format!(
                        "nothing states the language of this {this}: no lang or xml:lang on its \
                         element or around it (the package's dc:language has no effect on content \
                         documents). Reported once per document"
                    ),
                }
            },
            vec![],
        ));
    }

    let styles: Vec<String> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "style")
        .map(|n| {
            n.children()
                .filter(|c| c.is_text())
                .filter_map(|c| c.text())
                .collect()
        })
        .collect();
    facts.css_colors |= styles.iter().any(|c| sets_colors(c))
        || root
            .descendants()
            .any(|n| n.attr_no_ns("style").is_some_and(sets_colors));
    if missing.is_empty() {
        return shift;
    }
    let labels: HashSet<&str> = doc
        .descendants()
        .filter(|n| named_labels.contains(&n.id()))
        .filter_map(|n| n.attr_no_ns("for"))
        .collect();
    let own = parse_all(&styles);
    let mut hiding = HidingHere {
        own: cascade(&own),
        bytes: hiding.bytes + styles.iter().map(|c| c.len() as u64).sum::<u64>(),
        book: hiding,
        known: HashMap::new(),
    };
    for n in missing {
        let name = n.tag_name().name();
        let state = state[&n.id()];
        if name == "img"
            && n.attr_no_ns("role").is_some_and(|r| {
                matches!(r.split_whitespace().next(), Some("none" | "presentation"))
            })
            && !n.has_attr_no_ns("tabindex")
        {
            continue;
        }
        if name == "input"
            && (n.attr_no_ns("id").is_some_and(|id| labels.contains(id))
                || state.label.is_some_and(|l| named_labels.contains(&l)))
        {
            continue;
        }
        let captioned = name == "img"
            && state
                .figure
                .and_then(|f| figures.get(&f))
                .is_some_and(|f| f.caption_names(state.caption));
        if state.unsure || captioned || hiding.may_hide(n) {
            facts.unclear_images.push(Place {
                location: path.to_string(),
                position: Some(Position::of(n)),
            });
            continue;
        }
        out.findings.push(at_node(
            n,
            path,
            "A11Y-101",
            "a11y.image.no_text_alternative",
            Level::A,
            "WCAG 2.1, 1.1.1",
            format!(
                "this {name} has no text alternative: no alt, no aria-label or title with \
                 text in it, and no aria-labelledby that names an element. An image that is only decoration takes alt=\"\""
            ),
            vec![name.to_string()],
        ));
    }
    shift
}

fn check_title(root: roxmltree::Node, path: &str, facts: &mut Facts, findings: &mut Vec<Finding>) {
    let title = root
        .children()
        .filter(|n| is_html(n, "head"))
        .flat_map(|h| h.children())
        .find(|n| is_html(n, "title"));
    let filled = title.is_some_and(|t| {
        t.descendants()
            .filter_map(|n| n.is_text().then(|| n.text()).flatten())
            .any(|t| !t.trim().is_empty())
    });
    if filled {
        facts.titles = true;
        return;
    }
    let what = if title.is_some() {
        "the document's title is empty"
    } else {
        "the document has no title"
    };
    findings.push(at_node(
        title.unwrap_or(root),
        path,
        "A11Y-102",
        "a11y.document.title_missing",
        Level::A,
        "WCAG 2.1, 2.4.2",
        format!("{what}; many reading systems then announce the file name"),
        vec![],
    ));
}

/// The elements WCAG's failure F65 is about: `img`, `area` that is a link,
/// and an image button.
fn needs_alternative(n: &roxmltree::Node) -> bool {
    match n.tag_name().name() {
        "img" => true,
        "area" => n.has_attr_no_ns("href"),
        "input" => n
            .attr_no_ns("type")
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("image")),
        _ => false,
    }
}

/// What counts as something else to see or hear beside a figure's image.
const MEDIA: &[&str] = &[
    "img", "svg", "math", "audio", "video", "object", "iframe", "canvas", "embed", "input",
];

#[allow(clippy::too_many_arguments)]
fn at_node(
    node: roxmltree::Node,
    path: &str,
    id: &'static str,
    rule: &'static str,
    level: Level,
    clause: &'static str,
    text: String,
    params: Vec<String>,
) -> Finding {
    Finding {
        id,
        rule,
        level,
        clause,
        text,
        location: path.to_string(),
        position: Some(Position::of(node)),
        params,
        element_path: Some(node_path(node)),
    }
}

// --- could CSS hide this? -------------------------------------------------

/// The most work spent on the question for one book, in elements times bytes
/// of CSS. Past it the answer is "it may", which asks a person.
const HIDING_BUDGET: u64 = 1 << 30;

/// Whether the book's CSS could hide an element. Every stylesheet of the
/// book counts, linked from the document or not, and so does a rule inside
/// `@media`: "it may" is the safe answer, since it makes a question and not a
/// finding.
struct Hiding<'c> {
    shared: Cascade<'c, 'c>,
    bytes: u64,
    budget: u64,
}

fn parse_all(css: &[String]) -> Vec<styloria::Stylesheet<'_>> {
    css.iter()
        .filter(|c| could_hide(c))
        .map(|c| styloria::parse_stylesheet(c).0)
        .collect()
}

/// A cheap no: CSS that hides says one of these words, or escapes a letter.
fn could_hide(css: &str) -> bool {
    let css = css.to_ascii_lowercase();
    ["none", "hidden", "collapse", "var(", "\\"]
        .iter()
        .any(|w| css.contains(w))
}

fn cascade<'s, 'a>(sheets: &'s [styloria::Stylesheet<'a>]) -> Cascade<'s, 'a> {
    let sheets: Vec<Sheet> = sheets
        .iter()
        .map(|stylesheet| Sheet {
            stylesheet,
            conditional: true,
        })
        .collect();
    Cascade::new(&sheets)
}

/// [`Hiding`] with one document's own `style` elements.
struct HidingHere<'d, 'c> {
    book: &'d mut Hiding<'c>,
    own: Cascade<'d, 'd>,
    bytes: u64,
    known: HashMap<roxmltree::NodeId, bool>,
}

impl HidingHere<'_, '_> {
    /// Whether CSS may hide `n`, on it or on an element around it.
    fn may_hide(&mut self, n: roxmltree::Node) -> bool {
        let mut walked = Vec::new();
        let mut answer = false;
        for a in n.ancestors().filter(|a| a.is_element()) {
            if let Some(&known) = self.known.get(&a.id()) {
                answer = known;
                break;
            }
            walked.push(a.id());
            if self.hides(a) {
                answer = true;
                break;
            }
        }
        // True for everything walked: each lies at or below the element that
        // decided, or above it nothing did.
        for id in walked {
            self.known.insert(id, answer);
        }
        answer
    }

    fn hides(&mut self, n: roxmltree::Node) -> bool {
        let cost = self.bytes + 1;
        if self.book.budget < cost {
            return true;
        }
        self.book.budget -= cost;
        let inline = n
            .attr_no_ns("style")
            .filter(|s| could_hide(s))
            .map(|s| styloria::parse_block_contents(s).0);
        let element = Dom(n);
        [
            self.book.shared.style_for(&element, inline.as_deref()),
            self.own.style_for(&element, None),
        ]
        .iter()
        .any(|style| {
            [
                ("display", &["none"][..]),
                ("visibility", &["hidden", "collapse"]),
                ("content-visibility", &["hidden"]),
            ]
            .iter()
            .any(|(property, words)| {
                style.property(property).setters.iter().any(|s| {
                    let mut value = String::new();
                    styloria::serialize::serialize_values(
                        &s.candidate.declaration.node.value,
                        &mut value,
                    );
                    let value = value.trim().to_ascii_lowercase();
                    words.contains(&value.as_str()) || value.contains("var(")
                })
            })
        })
    }
}

/// A content document's element, as styloria's matcher asks about it.
#[derive(Clone, Copy)]
struct Dom<'a, 'input>(roxmltree::Node<'a, 'input>);

impl styloria::Element for Dom<'_, '_> {
    fn parent(&self) -> Option<Self> {
        self.0.parent_element().map(Dom)
    }
    fn prev_sibling(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(Dom)
    }
    fn next_sibling(&self) -> Option<Self> {
        self.0.next_sibling_element().map(Dom)
    }
    fn has_children(&self) -> bool {
        self.0.children().any(|c| c.is_element() || c.is_text())
    }
    fn local_name(&self) -> &str {
        self.0.tag_name().name()
    }
    fn namespace(&self) -> Option<&str> {
        self.0.tag_name().namespace()
    }
    fn attribute(&self, name: &str) -> Option<&str> {
        self.0.attr_no_ns(name)
    }
    fn attribute_ns(&self, uri: &str, name: &str) -> Option<&str> {
        self.0.attribute((uri, name))
    }
    fn is_html_document(&self) -> bool {
        false
    }
    fn pseudo_class(&self, _: &str) -> Match {
        Match::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const FULL: &str = r#"<meta property="schema:accessMode">textual</meta>
<meta property="schema:accessibilityFeature">structuralNavigation</meta>
<meta property="schema:accessibilityHazard">none</meta>
<meta property="schema:accessibilitySummary">Text only.</meta>
<meta property="schema:accessModeSufficient">textual</meta>"#;

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in files {
            z.start_file(*name, stored).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        buf
    }

    const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="O/p.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    fn package(version: &str, attrs: &str, meta: &str) -> String {
        format!(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="i"{attrs}><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:language>en</dc:language>{meta}</metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/><item id="s" href="s.css" media-type="text/css"/></manifest><spine><itemref idref="c"/></spine></package>"#
        )
    }

    fn check(package: &str, page: &str, css: &str) -> Accessibility {
        let bytes = zip(&[
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            ("O/p.opf", package),
            ("O/c.xhtml", page),
            ("O/s.css", css),
        ]);
        check_bytes(bytes, &Options::default())
    }

    fn page(body: &str) -> String {
        format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en"><head><title>T</title></head><body>{body}</body></html>"#
        )
    }

    fn ids(a: &Accessibility) -> Vec<&'static str> {
        a.findings.iter().map(|f| f.id).collect()
    }

    fn meta3(meta: &str) -> Vec<&'static str> {
        ids(&check(&package("3.0", "", meta), &page("<p>x</p>"), ""))
    }

    /// `&nbsp;` is declared by an XHTML DTD, so in EPUB 2 the document is read,
    /// and each position is the one in the file (paskal, issue #161).
    #[test]
    fn an_epub2_document_with_a_dtd_entity_is_checked() {
        let page = |space: &str| {
            format!(
                r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd"><html xmlns="http://www.w3.org/1999/xhtml"><head><title></title></head><body><canvas><img src="q.png"/></canvas><p><img src="p.png"/></p><p>One{space}two</p></body></html>"#
            )
        };
        let all = |version: &str, space: &str| {
            let a = check(&package(version, "", FULL), &page(space), "");
            let mut at: Vec<_> = a.findings.iter().map(|f| (f.id, f.position)).collect();
            for m in &a.manual {
                at.extend(m.places.iter().map(|p| (m.key, p.position)));
            }
            (at, a.not_checked.len())
        };
        let (at, skipped) = all("2.0", "&nbsp;");
        assert_eq!((at.clone(), skipped), all("2.0", "&#160;"));
        assert_eq!(skipped, 0);
        for id in ["A11Y-101", "A11Y-102", "A11Y-103", "image_unclear"] {
            assert!(
                at.iter().any(|(i, p)| *i == id && p.is_some()),
                "{id}: {at:?}"
            );
        }
        // Not an XHTML entity, and in EPUB 3 no DTD declares one.
        assert_eq!(all("2.0", "&nosuch;").1, 1);
        assert_eq!(all("3.0", "&nbsp;").1, 1);
    }

    fn body(body: &str, css: &str) -> (Vec<&'static str>, usize) {
        let a = check(&package("3.0", "", FULL), &page(body), css);
        let asked = a.manual.iter().find(|m| m.key == "image_unclear");
        (ids(&a), asked.map_or(0, |m| m.places.len()))
    }

    #[test]
    fn the_five_metadata_properties_in_each_versions_own_form() {
        const ALL: [&str; 5] = ["A11Y-001", "A11Y-002", "A11Y-003", "A11Y-004", "A11Y-005"];
        assert!(meta3(FULL).is_empty());
        assert_eq!(meta3(""), ALL);
        let old = FULL
            .replace("<meta property=\"", "<meta name=\"")
            .replace("\">", "\" content=\"")
            .replace("</meta>", "\"/>");
        let p = page("<p>x</p>");
        assert!(ids(&check(&package("2.0", "", &old), &p, "")).is_empty());
        for (version, meta, form) in [
            ("3.0", old.as_str(), "EPUB 2 form"),
            ("2.0", FULL, "EPUB 3 form"),
        ] {
            let a = check(&package(version, "", meta), &p, "");
            assert_eq!(ids(&a), ALL, "{version}");
            assert!(
                a.findings.iter().all(|f| f.text.contains(form)),
                "{version}"
            );
        }
        // With no version neither form is the wrong one.
        let unversioned = |m: &str| package("X", "", m).replace(" version=\"X\"", "");
        assert!(ids(&check(&unversioned(FULL), &p, "")).is_empty());
        assert!(ids(&check(&unversioned(&old), &p, "")).is_empty());
        // Empty, or about something else, is not there.
        assert_eq!(
            meta3(&FULL.replace(">textual<", "> <")),
            ["A11Y-001", "A11Y-005"]
        );
        assert_eq!(
            meta3(&FULL.replace("accessMode\"", "accessMode\" refines=\"#x\"")),
            ["A11Y-001"]
        );
    }

    #[test]
    fn a_prefix_is_read_by_what_it_is_declared_as() {
        let p = page("<p>x</p>");
        let mine = FULL.replace("schema:", "s:");
        for uri in ["http://schema.org/", "https://schema.org/"] {
            let attrs = format!(" prefix=\"s: {uri}\"");
            assert!(ids(&check(&package("3.0", &attrs, &mine), &p, "")).is_empty());
        }
        assert_eq!(ids(&check(&package("3.0", "", &mine), &p, "")).len(), 5);
        let rebound = " prefix=\"schema: http://example.org/\"";
        assert_eq!(ids(&check(&package("3.0", rebound, FULL), &p, "")).len(), 5);
    }

    #[test]
    fn a_conformance_claim_is_held_to_the_pattern_and_needs_an_evaluator() {
        let claim = |v: &str, by: &str| {
            meta3(&format!(
                "{FULL}<meta property=\"dcterms:conformsTo\" id=\"c\">{v}</meta>{by}"
            ))
        };
        const BY: &str = "<meta property=\"a11y:certifiedBy\" refines=\"#c\">Me</meta>";
        for good in [
            "EPUB Accessibility 1.1 - WCAG 2.1 Level AA",
            "\n  EPUB  Accessibility 1.1 -\tWCAG 2.2 Level A ",
            "EPUB Accessibility 1.2 - WCAG 2.0 Level AAA",
            "EPUB Accessibility 1.1 - WCAG 3.0 Level Silver",
        ] {
            assert!(claim(good, BY).is_empty(), "{good}");
            assert_eq!(claim(good, ""), ["A11Y-007"], "{good}");
        }
        for bad in [
            "EPUB Accessibility 1.1 - WCAG 2.1 AA",
            "EPUB accessibility 1.1 - WCAG 2.1 Level AA",
            "EPUB Accessibility 1.0 - WCAG 2.1 Level AA",
            "EPUB Accessibility 1.1 – WCAG 2.1 Level AA",
            "EPUB Accessibility 1.1 - WCAG 1.0 Level AA",
            "EPUB Accessibility 1.1 - WCAG 2.1 Level aa",
            "EPUB Accessibility",
        ] {
            assert_eq!(claim(bad, ""), ["A11Y-006"], "{bad}");
        }
        for other in [
            "none",
            "http://www.idpf.org/epub/a11y/accessibility-20170105.html#wcag-aa",
            "https://www.w3.org/TR/WCAG21/",
            "ÉPUB Accessibilité 1.1",
        ] {
            assert!(claim(other, "").is_empty(), "{other}");
        }
    }

    #[test]
    fn values_that_must_not_be_set_together() {
        for (a, b, clash) in [
            ("flashing", "none", true),
            ("flashing", "noFlashingHazard", true),
            ("noSoundHazard", "unknownSoundHazard", true),
            ("sound", "unknown", true),
            ("noFlashingHazard", "unknown", true),
            ("unknownFlashingHazard", "none", true),
            ("none", "unknown", true),
            // "should not", which is not "must not"
            ("none", "noFlashingHazard", false),
            ("unknown", "unknownSoundHazard", false),
            ("flashing", "noSoundHazard", false),
            ("flashing", "sound", false),
            ("none", "none", false),
            ("none", "myOwn", false),
        ] {
            assert_eq!(hazards_clash(a, b), clash, "{a} {b}");
            assert_eq!(hazards_clash(b, a), clash, "{b} {a}");
        }
        let with = |p: &str, v: &str| meta3(&format!("{FULL}<meta property=\"{p}\">{v}</meta>"));
        assert_eq!(with("schema:accessibilityHazard", "flashing"), ["A11Y-008"]);
        assert!(with("schema:accessibilityHazard", "none").is_empty());
        assert_eq!(with("schema:accessibilityFeature", "none"), ["A11Y-008"]);
        assert!(with("schema:accessibilityFeature", "MathML").is_empty());
    }

    #[test]
    fn an_image_needs_an_alternative_of_some_kind() {
        for fine in [
            r#"<img src="a" alt="A"/>"#,
            r#"<img src="a" alt=""/>"#,
            r#"<img src="a" title="A"/>"#,
            r#"<img src="a" aria-label="A"/>"#,
            r#"<img src="a" aria-label="" title="A"/>"#,
            r#"<img src="a" aria-labelledby="nope q"/><p id="q">A</p>"#,
            r#"<img src="a" role="presentation"/>"#,
            r#"<img src="a" aria-hidden="true"/>"#,
            r#"<p aria-hidden="true"><img src="a"/></p>"#,
            r#"<template><img src="a"/></template>"#,
            r#"<map name="m"><area/></map>"#,
            r#"<label for="go">Search</label><input id="go" type="image" src="a"/>"#,
            r#"<label>Go <input type="image" src="a"/></label>"#,
        ] {
            assert_eq!(body(fine, ""), (vec![], 0), "{fine}");
        }
        for bad in [
            r#"<p><img src="a"/></p>"#,
            r#"<img src="a" role="none" tabindex="0"/>"#,
            r#"<img src="a" aria-hidden="false"/>"#,
            r#"<img src="a" aria-labelledby="nope"/>"#,
            r#"<img src="a" aria-labelledby=""/>"#,
            r#"<img src="a" aria-label=""/>"#,
            r#"<img src="a" aria-label="  "/>"#,
            r#"<img src="a" title=""/>"#,
            r#"<map name="m"><area href="b" title=" "/></map>"#,
            r#"<map name="m"><area href="b"/></map>"#,
            r#"<input type="IMAGE" src="a"/>"#,
            r#"<label for="go"> </label><input id="go" type="image" src="a"/>"#,
        ] {
            assert_eq!(body(bad, ""), (vec!["A11Y-101"], 0), "{bad}");
        }
    }

    #[test]
    fn an_image_that_may_be_hidden_or_has_a_caption_is_a_question() {
        const IMG: &str = r#"<div class="d"><img class="x" src="a"/></div>"#;
        for css in [
            "img { display: none }",
            ".d { DISPLAY: NONE !important }",
            "@media amzn-kf8 { .x { visibility: hidden } }",
            ".x { display: var(--d) }",
            ".x { display: none } .x { display: block }",
        ] {
            assert_eq!(body(IMG, css), (vec![], 1), "{css}");
        }
        for css in [
            "",
            ".y { display: none }",
            "p img { display: none }",
            ".x { float: none; overflow: hidden }",
            ".x::before { display: none }",
            "/* .x { display: none } */",
        ] {
            assert_eq!(body(IMG, css), (vec!["A11Y-101"], 0), "{css}");
        }
        for asked in [
            r#"<img src="a" hidden=""/>"#,
            r#"<style>.q { display: none }</style><p class="q"><img src="a"/></p>"#,
            r#"<p style="display:none"><img src="a"/></p>"#,
            r#"<object data="b"><img src="a"/></object>"#,
            r#"<figure><p><img src="a"/></p><figcaption>A cat</figcaption></figure>"#,
        ] {
            assert_eq!(body(asked, ""), (vec![], 1), "{asked}");
        }
        for bad in [
            r#"<figure><img src="a"/><figcaption> </figcaption></figure>"#,
            r#"<figure><img src="a"/><p>More.</p><figcaption>A cat</figcaption></figure>"#,
            r#"<figure><img src="a"/></figure>"#,
        ] {
            assert_eq!(body(bad, ""), (vec!["A11Y-101"], 0), "{bad}");
        }
        assert_eq!(
            body(
                r#"<figure><img src="a"/><img src="b"/><figcaption>Cats</figcaption></figure>"#,
                ""
            ),
            (vec!["A11Y-101", "A11Y-101"], 0)
        );
    }

    #[test]
    fn a_document_needs_a_title_and_a_language() {
        let doc = |attrs: &str, head: &str, body: &str| {
            let p = format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml"{attrs}><head>{head}</head><body>{body}</body></html>"#
            );
            ids(&check(&package("3.0", "", FULL), &p, ""))
        };
        const T: &str = "<title>T</title>";
        const EN: &str = " lang=\"en\"";
        assert!(doc(EN, T, "<p>x</p>").is_empty());
        assert_eq!(doc(EN, "", "<p>x</p>"), ["A11Y-102"]);
        assert_eq!(doc(EN, "<title> \u{a0}</title>", ""), ["A11Y-102"]);
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><title>S</title></svg>"#;
        assert_eq!(doc(EN, "", svg), ["A11Y-102"]);

        assert_eq!(doc("", T, "<p>x</p><p>y</p>"), ["A11Y-103"]);
        assert_eq!(doc("", T, "<img src=\"a\" alt=\"Cover\"/>"), ["A11Y-103"]);
        assert_eq!(doc(" xml:lang=\"\"", T, "<p>x</p>"), ["A11Y-103"]);
        assert_eq!(doc("", T, "<p lang=\"en\">x</p><p>y</p>"), ["A11Y-103"]);
        let message = |attrs: &str| {
            let page = page("<p>x</p>").replace(" xml:lang=\"en\"", attrs);
            let a = check(&package("3.0", "", FULL), &page, "");
            assert_eq!(ids(&a), ["A11Y-103"], "{attrs}");
            a.findings[0].text.clone()
        };
        // `xml:lang` goes before `lang`, so an empty one hides it.
        assert!(message(" lang=\"tr\" xml:lang=\"\"").contains("lang=\"tr\""));
        for none in [
            "",
            " xml:lang=\"\"",
            " lang=\"\"",
            " lang=\"\" xml:lang=\"\"",
        ] {
            assert!(message(none).starts_with("nothing states"), "{none}");
        }
        for fine in [
            "<p lang=\"en\">x</p>",
            "<div xml:lang=\"en\"><p>x</p></div>",
            "<p>12 * 3</p>",
            "<p><img src=\"a\" alt=\"\"/></p>",
            "<p lang=\"en\"><img src=\"a\" alt=\"A cat\"/></p>",
            "<script>var x;</script>",
            "<p aria-hidden=\"true\">x</p>",
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>x</mi></math>",
        ] {
            assert!(doc("", T, fine).is_empty(), "{fine}");
        }
        assert!(doc(EN, T, "<p lang=\"\">zxx</p>").is_empty());
        let pragma = format!("{T}<meta http-equiv=\"Content-Language\" content=\"en\"/>");
        assert!(doc("", &pragma, "<p>x</p>").is_empty());
    }

    #[test]
    fn what_cannot_be_read_is_said() {
        let a = check_bytes(b"no zip".to_vec(), &Options::default());
        assert!(!a.checked && a.findings.is_empty() && a.not_checked.len() == 1);
        let a = check("<package", &page(""), "");
        assert!(!a.checked && a.manual.is_empty() && a.not_checked.len() == 1);
        assert!(a.render_human().contains("not checked"));
        let a = check(&package("3.0", "", FULL), "<html", "");
        assert!(a.checked);
        assert_eq!(a.not_checked[0].location.as_deref(), Some("O/c.xhtml"));
    }

    #[test]
    fn a_spine_item_that_is_not_xhtml_is_named() {
        let with = |media: &str, spine: &str| {
            let p = package("3.0", "", FULL)
                .replace(
                    "</manifest>",
                    &format!("<item id=\"h\" href=\"h.html\" media-type=\"{media}\"/></manifest>"),
                )
                .replace("</spine>", &format!("{spine}</spine>"));
            check(&p, &page(""), "").not_checked
        };
        for media in ["text/html", "image/svg+xml", "image/jpeg"] {
            let n = with(media, "<itemref idref=\"h\"/><itemref idref=\"h\"/>");
            assert_eq!(n.len(), 1, "{media}");
            assert_eq!(n[0].location.as_deref(), Some("O/h.html"));
            assert!(n[0].reason.contains(media));
            assert!(with(media, "").is_empty(), "{media}");
        }
    }

    #[test]
    fn the_questions_follow_what_the_book_holds() {
        let keys = |b: &str| -> Vec<&str> {
            check(&package("3.0", "", FULL), &page(b), "")
                .manual
                .iter()
                .map(|m| m.key)
                .collect()
        };
        assert_eq!(keys("<p>1</p>"), ["title_quality", "metadata_true"]);
        assert!(keys("<video src=\"v\"/>").contains(&"audio_video"));
        assert!(keys("<p><a href=\"b\">x</a></p>").contains(&"link_purpose"));
        assert!(keys("<p style=\"color:red\">x</p>").contains(&"color"));
        let math = format!("{FULL}<meta property=\"schema:accessibilityFeature\">MathML</meta>");
        let asked = |meta: &str, b: &str| {
            let a = check(&package("3.0", "", meta), &page(b), "");
            assert!(a.findings.is_empty());
            a.manual.iter().any(|m| m.key == "mathml_claimed")
        };
        assert!(asked(&math, "<p>\\(x^2\\)</p>"));
        assert!(!asked(FULL, "<p>x</p>"));
        assert!(!asked(
            &math,
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>x</mi></math>"
        ));
    }

    /// The findings and how many places are asked about, for a book whose
    /// navigation document holds `nav` and whose one page holds `body`.
    fn pages(version: &str, nav: &str, body: &str) -> (Vec<String>, usize) {
        let meta = if version == "2.0" {
            FULL.replace("<meta property=\"", "<meta name=\"")
                .replace("\">", "\" content=\"")
                .replace("</meta>", "\"/>")
        } else {
            FULL.to_string()
        };
        let p = package(version, "", &meta).replace(
            "</manifest>",
            r#"<item id="n" href="t/n.xhtml" properties="nav" media-type="application/xhtml+xml"/></manifest>"#,
        );
        let ns = |b: &str| {
            page(b).replace(
                "<html ",
                "<html xmlns:epub=\"http://www.idpf.org/2007/ops\" ",
            )
        };
        let a = check_bytes(
            zip(&[
                ("mimetype", "application/epub+zip"),
                ("META-INF/container.xml", CONTAINER),
                ("O/p.opf", &p),
                ("O/c.xhtml", &ns(body)),
                ("O/s.css", ""),
                ("O/t/n.xhtml", &ns(nav)),
            ]),
            &Options::default(),
        );
        let found = a.findings.iter().map(|f| {
            assert_eq!(f.location, "O/c.xhtml");
            assert!(f.position.is_some());
            format!("{} {}", f.id, f.params.join("/"))
        });
        let asked = a.manual.iter().find(|m| m.key == "page_link_unclear");
        (found.collect(), asked.map_or(0, |m| m.places.len()))
    }

    fn list(hrefs: &[&str]) -> String {
        let items: String = hrefs
            .iter()
            .map(|h| format!("<li><a href=\"{h}\">1</a></li>"))
            .collect();
        format!("<nav epub:type=\"page-list\"><ol>{items}</ol></nav>")
    }

    const TWO: &str = r#"<p><span epub:type="pagebreak" id="p1">1</span>One.</p><p>Two <span role="doc-pagebreak" id="p2"/>two.</p>"#;

    #[test]
    fn page_break_markers_need_a_page_list_that_links_them_all() {
        let found = |v: &str, nav: &str, b: &str| {
            let (found, asked) = pages(v, nav, b);
            assert_eq!(asked, 0, "{nav} {b}");
            found
        };
        assert!(found("3.0", "", "<p>x</p>").is_empty());
        assert_eq!(found("3.0", "", TWO), ["A11Y-009 2"]);
        let both = list(&["../c.xhtml#p1", "../c.xhtml#p%32"]);
        assert!(found("3.0", &both, TWO).is_empty());
        let one = list(&["../c.xhtml#p1", "n.xhtml#p2", "https://e.org/c.xhtml#p2"]);
        assert_eq!(found("3.0", &one, TWO), ["A11Y-010 1/2"]);
        assert_eq!(found("3.0", &list(&[]), TWO), ["A11Y-010 2/2"]);
        let no_id = TWO.replace(" id=\"p2\"", "");
        assert_eq!(found("3.0", &both, &no_id), ["A11Y-010 1/2"]);
        // An image is content, so the link before it is to another place.
        let image = r#"<p>T<a id="p1"/><img src="i" alt="i"/><span epub:type="pagebreak"/></p>"#;
        assert_eq!(found("3.0", &both, image), ["A11Y-010 1/1"]);
        // EPUB 2 has no markup for a page break.
        assert!(found("2.0", "", TWO).is_empty());
        for none in [
            r#"<template><span epub:type="pagebreak"/></template>"#,
            r#"<p hidden=""><span epub:type="pagebreak"/></p>"#,
            r#"<p epub:type="x:pagebreak" role="none doc-pagebreak">x</p>"#,
        ] {
            assert!(found("3.0", "", none).is_empty(), "{none}");
        }
        let hidden = r#"<p><span epub:type="pagebreak" aria-hidden="true"/>x</p>"#;
        assert_eq!(found("3.0", "", hidden), ["A11Y-009 1"]);
    }

    #[test]
    fn a_link_to_the_place_of_a_marker_is_a_question() {
        for (href, body) in [
            (
                "../c.xhtml",
                r#"<section><span epub:type="pagebreak"/><p>x</p></section>"#,
            ),
            (
                "../c.xhtml#a",
                r#"<p>x<a id="a"/><span epub:type="pagebreak" id="p"/>y</p>"#,
            ),
            (
                "../c.xhtml#a",
                r#"<p>x<span epub:type="pagebreak" id="p">5</span> <a name="a"/>y</p>"#,
            ),
            (
                "../c.xhtml#a",
                r#"<p>x<span epub:type="pagebreak"><b id="a">5</b></span>y</p>"#,
            ),
            (
                "../c.xhtml#epubcfi(/4/2)",
                r#"<p>x<span epub:type="pagebreak"/>y</p>"#,
            ),
        ] {
            assert_eq!(pages("3.0", &list(&[href]), body), (vec![], 1), "{body}");
        }
        let far = r#"<p>x<span epub:type="pagebreak"/>y</p>"#;
        let (found, asked) = pages("3.0", &list(&["../c.xhtml"]), far);
        assert_eq!((found, asked), (vec!["A11Y-010 1/1".to_string()], 0));
        // A `base` moves every link, and a navigation document that cannot be
        // read may hold the list: neither proves anything.
        let base = format!("<base href=\"../\"/>{}", list(&["c.xhtml#p1"]));
        assert_eq!(pages("3.0", &base, TWO), (vec![], 0));
        assert_eq!(pages("3.0", "<nav>", TWO), (vec![], 0));
    }

    /// The output must not promise what no program can know.
    #[test]
    fn the_section_never_calls_a_book_accessible() {
        let a = check(&package("3.0", "", FULL), &page("<p>x</p>"), "");
        assert!(a.findings.is_empty());
        let out = a.render_human().to_lowercase();
        assert!(out.contains("need a person"));
        for word in ["compliant", "conforms", "is accessible", "valid"] {
            assert!(!out.contains(word), "{word}");
        }
    }
}
