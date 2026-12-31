//! MathML content-model checks - reverse-engineered from the real corpus's
//! 5 error fixtures plus 8 matched valid fixtures for `annotation-xml`
//! (several rules only resolve by diffing matched pairs):
//!
//! - A `<math>` element's own content (outside any `annotation`/
//!   `annotation-xml`) must be Presentation MathML - using Content MathML
//!   elements (`apply`, `cn`, ...) directly is `RSC-005`.
//! - `annotation-xml`'s `encoding` attribute must be one of a closed, real
//!   enumeration; an unrecognized value is `RSC-005` and short-circuits
//!   every other check below (the real fixture expects exactly one
//!   finding, not a cascade).
//! - `name` is required, and constrained to exactly `"contentequiv"`,
//!   *only* when `encoding` is a Content-MathML value - confirmed via a
//!   real fixture where an XHTML-encoded annotation omits `name`
//!   entirely and is valid.
//! - When `encoding` is a Presentation-MathML value, the annotation's own
//!   content must also be Presentation MathML (reuses the same allowlist
//!   walk as the top-level check).

use std::collections::HashSet;

use crate::ids::*;
use crate::report::{Position, Report, Severity};
use crate::xmlext::NodeExt;

pub(crate) const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

/// Real Presentation MathML (MathML3 §3) element vocabulary, taken from the
/// element definitions in epubcheck's own `mod/mathml/mathml3-presentation.rnc`
/// rather than assembled by hand.
///
/// Anything inside `<math>` that is not on this list is reported as Content
/// MathML used directly, so a **missing** entry is a false positive on valid
/// markup - which is what happened: the elementary-mathematics family
/// (`mstack`, `mlongdiv`, `msrow`, `msline`, `msgroup`, `mscarries`,
/// `mscarry` - long division and column arithmetic) and the alignment pair
/// (`maligngroup`, `malignmark`) were all absent, so a textbook typesetting
/// a long division was told its Presentation MathML was Content MathML.
///
/// Keep it derived from the grammar. "Deliberately generous" was the previous
/// note here and it was still nine elements short, because a hand-written
/// list is generous only about the elements its author thought of.
pub(crate) const PRESENTATION_ELEMENTS: &[&str] = &[
    "mi",
    "mn",
    "mo",
    "mtext",
    "mspace",
    "ms",
    "mglyph",
    "mrow",
    "mfrac",
    "msqrt",
    "mroot",
    "mstyle",
    "merror",
    "mpadded",
    "mphantom",
    "mfenced",
    "menclose",
    "msub",
    "msup",
    "msubsup",
    "munder",
    "mover",
    "munderover",
    "mmultiscripts",
    "mprescripts",
    "none",
    "mtable",
    "mtr",
    "mlabeledtr",
    "mtd",
    "maction",
    "semantics",
    // Elementary mathematics (MathML3 §3.6): long division and the
    // column-arithmetic layouts.
    "mstack",
    "mlongdiv",
    "msrow",
    "msline",
    "msgroup",
    "mscarries",
    "mscarry",
    // Alignment markers (MathML3 §3.5.5).
    "maligngroup",
    "malignmark",
];

const CONTENT_ENCODINGS: &[&str] = &["MathML-Content", "application/mathml-content+xml"];
const PRESENTATION_ENCODINGS: &[&str] = &[
    "MathML-Presentation",
    "application/mathml-presentation+xml",
    "MathML",
];
const XHTML_ENCODINGS: &[&str] = &["application/xhtml+xml", "text/html"];
const SVG_ENCODINGS: &[&str] = &["SVG1.1"];

/// Where a grammar already reported RSC-005 in the document at `path`, as line
/// and column. Collected once per document, not asked per element.
pub(crate) fn grammar_blamed(report: &Report, path: &str) -> HashSet<(u32, u32)> {
    report
        .messages
        .iter()
        .filter(|m| {
            m.id == RSC_005 && m.violation_kind.is_some() && m.location.as_deref() == Some(path)
        })
        .filter_map(|m| m.position.map(|p| (p.line, p.column)))
        .collect()
}

/// Entry point: checks a `<math>` element's own top-level content, plus
/// every `annotation-xml` found anywhere within it (however deeply nested
/// under `semantics`).
///
/// `blamed` is [`grammar_blamed`] for the document at `path`.
pub(crate) fn check_math_element(
    math: roxmltree::Node,
    path: &str,
    blamed: &HashSet<(u32, u32)>,
    report: &mut Report,
) {
    check_presentation_content(math, path, blamed, report);
    for anno in math.descendants().skip(1).filter(|n| {
        n.is_element()
            && n.tag_name().name() == "annotation-xml"
            && n.tag_name().namespace() == Some(MATHML_NS)
    }) {
        check_annotation_xml(anno, path, blamed, report);
    }
}

/// Walks `node`'s MathML-namespaced children, **not recursing past**
/// `annotation`/`annotation-xml` (their content has its own, separate
/// rules - `check_annotation_xml`). Anything else not in
/// `PRESENTATION_ELEMENTS` is `RSC-005`.
fn check_presentation_content(
    node: roxmltree::Node,
    path: &str,
    blamed: &HashSet<(u32, u32)>,
    report: &mut Report,
) {
    for child in node.children().filter(|n| n.is_element()) {
        if child.tag_name().namespace() != Some(MATHML_NS) {
            continue;
        }
        let name = child.tag_name().name();
        if matches!(name, "annotation" | "annotation-xml") {
            continue;
        }
        if !PRESENTATION_ELEMENTS.contains(&name) {
            // The content grammar reaches most of MathML now and blames the
            // same element first, so this pushed a second RSC-005 at the
            // same position (`mathml-contentmathml-error`: four findings to
            // epubcheck's two). It stays for what the grammar does not reach
            // (inside `annotation-xml` and `epub:switch`, where the corpus
            // misses two fixtures without it), and stands aside where the
            // grammar already spoke.
            let at = Position::of(child);
            if blamed.contains(&(at.line, at.column)) {
                continue;
            }
            report.push_node(
                RSC_005,
                Severity::Error,
                format!("element \"{name}\" not allowed here"),
                path,
                child,
                "mathml.presentation.unrecognized_element",
                vec![name.to_string()],
            );
            // Don't recurse further into an already-rejected subtree -
            // confirmed via the real corpus fixture, which reports exactly
            // one finding per invalid Content-MathML subtree (its own
            // nested elements aren't separately flagged too).
            continue;
        }
        check_presentation_content(child, path, blamed, report);
    }
}

/// Does this annotation hold Content MathML, directly or in a `semantics`?
fn holds_content_mathml(n: roxmltree::Node) -> bool {
    n.children()
        .filter(|c| c.is_element() && c.tag_name().namespace() == Some(MATHML_NS))
        .any(|c| match c.tag_name().name() {
            "annotation" | "annotation-xml" => false,
            "semantics" => holds_content_mathml(c),
            name => !PRESENTATION_ELEMENTS.contains(&name),
        })
}

fn check_annotation_xml(
    anno: roxmltree::Node,
    path: &str,
    blamed: &HashSet<(u32, u32)>,
    report: &mut Report,
) {
    let encoding = anno.attr_no_ns("encoding");
    let is_content = encoding.is_some_and(|e| CONTENT_ENCODINGS.contains(&e));
    let is_presentation = encoding.is_some_and(|e| PRESENTATION_ENCODINGS.contains(&e));
    let is_xhtml = encoding.is_some_and(|e| XHTML_ENCODINGS.contains(&e));
    let is_svg = encoding.is_some_and(|e| SVG_ENCODINGS.contains(&e));

    // MathML 3 § 5.1 has `encoding` name the data format and closes no list, so
    // another value is wrong only on Content MathML, for which EPUB 3.3
    // § 6.1.4.1 gives two.
    let known = is_content || is_presentation || is_xhtml || is_svg;
    if encoding.is_some() && !known {
        if !holds_content_mathml(anno) {
            return;
        }
        report.push_node(
            RSC_005,
            Severity::Error,
            "value of attribute \"encoding\" is invalid; for Content MathML it must be \
             \"MathML-Content\" or \"application/mathml-content+xml\""
                .to_string(),
            path,
            anno,
            "mathml.annotation_xml.invalid_encoding",
            vec![encoding.unwrap_or("").to_string()],
        );
        // Avoid a cascading, contradictory content-model finding once the
        // encoding itself is already known to be bogus.
        return;
    }

    if is_content {
        match anno.attr_no_ns("name") {
            None => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "element \"annotation-xml\" missing required attribute \"name\"",
                    path,
                    anno,
                    "mathml.annotation_xml.missing_name",
                    Vec::new(),
                );
            }
            Some(n) if n != "contentequiv" => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "value of attribute \"name\" is invalid",
                    path,
                    anno,
                    "mathml.annotation_xml.invalid_name",
                    vec![n.to_string()],
                );
            }
            _ => {}
        }
    }

    if is_presentation {
        check_presentation_content(anno, path, blamed, report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Report;

    fn doc(xml: &str) -> roxmltree::Document<'_> {
        crate::ocf::parse_xml(xml).unwrap()
    }

    fn ids(report: &Report) -> Vec<&'static str> {
        report.messages.iter().map(|m| m.id).collect()
    }

    fn math_of<'a>(d: &'a roxmltree::Document<'a>) -> roxmltree::Node<'a, 'a> {
        d.descendants()
            .find(|n| n.tag_name().name() == "math" && n.tag_name().namespace() == Some(MATHML_NS))
            .unwrap()
    }

    /// The Presentation vocabulary must cover MathML3 §3 in full, because
    /// anything missing from it is reported as Content MathML used directly
    /// — a false positive on valid markup, not a missed check.
    ///
    /// The elementary-mathematics family (long division, column arithmetic)
    /// and the alignment markers were absent, so a textbook typesetting a
    /// long division was told its Presentation MathML was Content MathML.
    #[test]
    fn elementary_and_alignment_presentation_elements_are_recognised() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<mstack><msrow><mn>12</mn></msrow><msline/></mstack>",
            "<mlongdiv><mn>3</mn><mn>9</mn></mlongdiv>",
            "<mtable><mtr><mtd><maligngroup/><malignmark/><mn>1</mn></mtd></mtr></mtable>",
            "</math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(
            report.messages.is_empty(),
            "valid Presentation MathML must be accepted; got {:?}",
            report.messages.iter().map(|m| &m.text).collect::<Vec<_>>()
        );
    }

    /// The other direction, unchanged: Content MathML at the top level of
    /// `<math>` is still an error. Widening the vocabulary must not have
    /// widened it into accepting `apply`/`ci`.
    #[test]
    fn content_mathml_is_still_rejected_after_widening() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<apply><ci>x</ci></apply></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(
            !report.messages.is_empty(),
            "Content MathML must still fail"
        );
    }

    #[test]
    fn rejects_content_mathml_at_top_level() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<apply><csymbol cd=\"arith1\">times</csymbol><ci>x</ci></apply>",
            "</math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert_eq!(ids(&report), vec![RSC_005]);
    }

    #[test]
    fn accepts_presentation_mathml() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow>",
            "</math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn annotation_xml_content_encoding_requires_name() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mrow><mi>a</mi></mrow>",
            "<annotation-xml encoding=\"MathML-Content\"><apply><and/></apply></annotation-xml>",
            "</semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert_eq!(ids(&report), vec![RSC_005]);
    }

    #[test]
    fn annotation_xml_content_encoding_name_must_be_contentequiv() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mrow><mi>a</mi></mrow>",
            "<annotation-xml encoding=\"MathML-Content\" name=\"alternate-representation\">",
            "<apply><and/></apply></annotation-xml>",
            "</semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert_eq!(ids(&report), vec![RSC_005]);
    }

    #[test]
    fn annotation_xml_content_encoding_valid_with_contentequiv() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mrow><mi>a</mi></mrow>",
            "<annotation-xml name=\"contentequiv\" encoding=\"MathML-Content\">",
            "<apply><and/></apply></annotation-xml>",
            "</semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn annotation_xml_presentation_encoding_rejects_content_mathml() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mrow><mi>a</mi></mrow>",
            "<annotation-xml encoding=\"MathML-Presentation\" name=\"contentequiv\">",
            "<apply><and/></apply></annotation-xml>",
            "</semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert_eq!(ids(&report), vec![RSC_005]);
    }

    #[test]
    fn annotation_xml_xhtml_encoding_needs_no_name() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mfrac><mi>a</mi><mi>b</mi></mfrac>",
            "<annotation-xml encoding=\"application/xhtml+xml\">",
            "<span xmlns=\"http://www.w3.org/1999/xhtml\">a over b</span>",
            "</annotation-xml></semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn annotation_xml_invalid_encoding_reports_once() {
        let found = |encoding: &str, inner: &str| {
            let xml = format!(
                "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><semantics>\
                 <mfrac><mi>a</mi><mi>b</mi></mfrac>\
                 <annotation-xml encoding=\"{encoding}\">{inner}</annotation-xml>\
                 </semantics></math>"
            );
            let d = doc(&xml);
            let mut report = Report::new();
            check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
            ids(&report)
        };
        const CONTENT: &str = "<apply><divide/><ci>a</ci><ci>b</ci></apply>";
        assert_eq!(found("application/x-unknown", CONTENT), vec![RSC_005]);
        // MathML 3 closes no list of formats for what is not Content MathML.
        for (encoding, inner) in [
            (
                "application/openmath+xml",
                r#"<OMOBJ xmlns="http://www.openmath.org/OpenMath"/>"#,
            ),
            (
                "application/xml+xhtml",
                r#"<span xmlns="http://www.w3.org/1999/xhtml">a over b</span>"#,
            ),
        ] {
            assert!(found(encoding, inner).is_empty(), "{encoding}");
        }
    }

    #[test]
    fn annotation_xml_svg_encoding_is_lenient() {
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">",
            "<semantics><mfrac><mi>a</mi><mi>b</mi></mfrac>",
            "<annotation-xml encoding=\"SVG1.1\" name=\"alternate-representation\">",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><desc>d</desc></svg>",
            "</annotation-xml></semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn annotation_xml_xhtml_encoding_permits_nested_math() {
        // A real corpus fixture nests <math> inside an xhtml-encoded
        // annotation and is explicitly valid, despite the fixture's own
        // comment suggesting real epubcheck's Schematron might otherwise
        // object - no scenario enforces that here, so this must stay lenient.
        let xml = concat!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" xmlns:x=\"http://www.w3.org/1999/xhtml\">",
            "<semantics><mrow><mi>a</mi></mrow>",
            "<annotation-xml encoding=\"application/xhtml+xml\" name=\"alternate-representation\">",
            "<x:p>text</x:p><math><mtext>sin(x)+5</mtext></math>",
            "</annotation-xml></semantics></math>"
        );
        let d = doc(xml);
        let mut report = Report::new();
        check_math_element(math_of(&d), "c.xhtml", &HashSet::new(), &mut report);
        assert!(report.messages.is_empty());
    }
}
