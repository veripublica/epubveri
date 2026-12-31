//! EPUB 3 §7 Navigation Document content model: the four defined `nav`
//! types (`toc`/`page-list`/`landmarks`, plus any other named type) each
//! restrict their own content - an optional heading, then a required
//! `<ol>` of `<li>`s whose own content model is `(a|span), ol?`. A `<nav>`
//! with no `epub:type` at all is completely unrestricted (confirmed via a
//! real fixture using arbitrary markup in one).

use crate::ids::*;
use crate::report::{Report, Severity};
use crate::xmlext::NodeExt;
use crate::xmlext::XmlTokens;

const EPUB_NS: &str = "http://www.idpf.org/2007/ops";
const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";

/// Does this `nav` carry the type `ty`? `epub:type` is a list of tokens (EPUB
/// 3.3 § C.2); epubcheck compares the whole value.
pub(crate) fn nav_is(nav: roxmltree::Node, ty: &str) -> bool {
    nav.attribute((EPUB_NS, "type"))
        .is_some_and(|v| v.xml_tokens().any(|t| t == ty))
}

/// Does a nav label (`<a>`/`<span>`) or a heading carry text?
///
/// epubcheck asks one expression in all three places (`epub-nav-30.sch`,
/// patterns `link-labels`, `span-labels` and `heading-content`):
///
/// ```text
/// string-length(normalize-space(string-join(.|./html:img/@alt|.//@aria-label))) > 0
/// ```
///
/// That expression looks for the `alt` on a direct child only. EPUB 3.3 § 7.3
/// asks for "a non-zero-length text label after concatenation of all child
/// content", at any depth, so the four sources here are:
///
/// 1. the element's own string value - every descendant text node;
/// 2. the `alt` of an `<img>` at any depth;
/// 3. an `aria-label` on the element or on any descendant;
/// 4. the element's own `title`, where it holds embedded content: "the element
///    MUST also contain a title attribute with an alternate text rendering".
///
/// **Blank means XML-blank, not Unicode-blank.** `normalize-space()` strips
/// exactly space, tab, CR and LF, so `<span>&#160;</span>` is a label with
/// text in it. This used `str::trim`, whose Unicode `White_Space` includes
/// NO-BREAK SPACE, and so reported "must contain text" on a book epubcheck
/// passes - 3 books of an external 2,798-book run, 2 of them changing verdict.
/// [`is_xml_blank`] exists for exactly this trap and names four sites it was
/// written for; this was the fifth and it was missed.
fn has_label_text(n: roxmltree::Node) -> bool {
    let texty = |s: &str| !crate::xmlext::is_xml_blank(s);
    let text = n
        .descendants()
        .filter(|d| d.is_text())
        .filter_map(|d| d.text())
        .any(texty);
    let img_alt = || {
        n.descendants()
            .filter(|c| c.is_element() && c.tag_name().name() == "img")
            .filter_map(|c| c.attr_no_ns("alt"))
            .any(texty)
    };
    // roxmltree's `descendants()` yields the node itself first, which is the
    // `descendant-or-self` step the XPath needs - do not narrow it to children.
    let aria_label = || {
        n.descendants()
            .filter_map(|d| d.attr_no_ns("aria-label"))
            .any(texty)
    };
    let title = || {
        const EMBEDDED: [&str; 10] = [
            "audio", "canvas", "embed", "iframe", "img", "math", "object", "picture", "svg",
            "video",
        ];
        n.attr_no_ns("title").is_some_and(texty)
            && n.descendants()
                .any(|d| d.is_element() && EMBEDDED.contains(&d.tag_name().name()))
    };
    text || img_alt() || aria_label() || title()
}

/// `hidden` takes the empty value, `hidden` or `until-found`, in any case (HTML
/// § 6.1).
fn check_hidden_attrs(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(v) = n.attr_no_ns("hidden")
            && !["", "hidden", "until-found"]
                .iter()
                .any(|k| v.eq_ignore_ascii_case(k))
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                "value of attribute \"hidden\" is invalid",
                path,
                n,
                "navdoc.hidden_attribute.invalid_value",
                vec![v.to_string()],
            );
        }
    }
}

/// RSC-005 for the first run of non-blank text directly inside a restricted
/// `nav` or `li`, whose content models hold elements only. One finding per
/// parent, as with the `li` that has no element at all.
fn report_stray_text(parent: roxmltree::Node, rule: &'static str, path: &str, report: &mut Report) {
    if let Some(text) = parent
        .children()
        .find(|c| c.is_text() && c.text().is_some_and(|t| !crate::xmlext::is_xml_blank(t)))
    {
        report.push_node_text(
            RSC_005,
            Severity::Error,
            format!("text not allowed inside \"{}\"", parent.tag_name().name()),
            path,
            text,
            rule,
            Vec::new(),
        );
    }
}

/// RSC-005 for each XHTML element after the last place the content model has
/// room for one. An element from another namespace already has its finding
/// from the document-wide foreign-element check.
fn report_extra_children(
    extras: &[roxmltree::Node],
    rule: &'static str,
    path: &str,
    report: &mut Report,
) {
    for extra in extras
        .iter()
        .filter(|n| n.tag_name().namespace() == Some(XHTML_NS))
    {
        let name = extra.tag_name().name();
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"{name}\" not allowed here"),
            path,
            *extra,
            rule,
            vec![name.to_string()],
        );
    }
}

/// One `<li>`'s content model: its first element child must be `<a>` or
/// `<span>` (the "label"); anything else (e.g. a bare nested `<ol>`) is
/// "not allowed yet". A `<span>` label has no link of its own, so a
/// nested `<ol>` sub-navigation is *required* right after it; an `<a>`
/// label may optionally be followed by one. `page-list`/`landmarks`
/// specifically don't allow nested sublists at all (a warning, not a
/// content-model error - confirmed via a real fixture using otherwise-
/// correct ordering that still gets flagged).
fn check_li(li: roxmltree::Node, ty: &str, path: &str, report: &mut Report) {
    let children: Vec<_> = li.children().filter(|c| c.is_element()).collect();
    let Some(label) = children.first() else {
        // No element child at all, so there is no label. This returned
        // silently until Doitsu reported it (MobileRead 374286 #281):
        // `<li></li>` inside a `page-list` nav drew nothing from us and
        // `element "li" incomplete` from epubcheck.
        //
        // **Widening the report is what found the rest of the class.** His
        // case was the empty one; probing the boundary showed epubcheck also
        // rejects whitespace-only (same single message) and text-only — and
        // for text it gives *two*, one for the text standing where the label
        // should be and one for the label still being absent. All four shapes
        // fell through this one `return`.
        if let Some(text) = li
            .children()
            .find(|c| c.is_text() && c.text().is_some_and(|t| !crate::xmlext::is_xml_blank(t)))
        {
            // One per `<li>`, which is what epubcheck gives. Several text
            // runs with no element between them needs a comment or a PI to
            // split them, and the second run is the same mistake as the
            // first.
            report.push_node_text(
                RSC_005,
                Severity::Error,
                "text not allowed here; expected element \"a\" or \"span\"",
                path,
                text,
                "navdoc.li.stray_text",
                Vec::new(),
            );
        }
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"li\" incomplete; expected element \"a\" or \"span\"",
            path,
            li,
            "navdoc.li.missing_label",
            Vec::new(),
        );
        return;
    };
    let label_name = label.tag_name().name();
    if !matches!(label_name, "a" | "span") {
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"{label_name}\" not allowed yet; expected element \"a\" or \"span\""),
            path,
            *label,
            "navdoc.li.invalid_label",
            vec![label_name.to_string()],
        );
        return;
    }
    report_stray_text(li, "navdoc.li.stray_text", path, report);
    let nested_ol = children.get(1).filter(|c| c.tag_name().name() == "ol");
    // EPUB 3.3 `sec-nav-def-model`: one label, then at most one list.
    let allowed = 1 + usize::from(nested_ol.is_some());
    report_extra_children(
        &children[allowed.min(children.len())..],
        "navdoc.li.unexpected_child",
        path,
        report,
    );
    if label_name == "span" && nested_ol.is_none() {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"li\" incomplete; missing required element \"ol\"",
            path,
            li,
            "navdoc.li.span_missing_ol",
            Vec::new(),
        );
    }
    if let Some(ol) = nested_ol {
        if matches!(ty, "page-list" | "landmarks") {
            report.push_node(
                RSC_017,
                Severity::Warning,
                format!("the \"{ty}\" nav should have no nested sublists"),
                path,
                *ol,
                "navdoc.nav.nested_sublist_not_allowed",
                vec![ty.to_string()],
            );
        }
        check_ol(*ol, ty, path, report);
    }
}

/// An `<ol>` (top-level or nested) must have at least one `<li>`.
///
/// The message names what is missing, like its `<li>` sibling above and like
/// epubcheck: `element "ol" incomplete; missing required element "li"`. It said
/// only the first half until DNSB's file (MobileRead #268) put the two outputs
/// side by side - the same finding on the same line, ours telling the author
/// less about it.
fn check_ol(ol: roxmltree::Node, ty: &str, path: &str, report: &mut Report) {
    let lis: Vec<_> = ol
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "li")
        .collect();
    if lis.is_empty() {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"ol\" incomplete; missing required element \"li\"",
            path,
            ol,
            "navdoc.ol.empty",
            Vec::new(),
        );
        return;
    }
    for li in lis {
        check_li(li, ty, path, report);
    }
}

/// A restricted `<nav>`'s own children: `[heading]? <ol>`.
fn check_nav_content_model(nav: roxmltree::Node, ty: &str, path: &str, report: &mut Report) {
    let children: Vec<_> = nav.children().filter(|c| c.is_element()).collect();
    // The heading is optional in every restricted nav: EPUB 3.3 § 7.3 has
    // "h1-h6 [0 or 1]", and § 7.4.5 adds no requirement for other types.
    // epubcheck 5.4.0 requires one there (`epub-nav-30.sch`, `req-heading`).
    //
    let idx = usize::from(children.first().is_some_and(|first| {
        matches!(
            first.tag_name().name(),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
        )
    }));
    // `epub-nav-30.sch`'s `flat-nav`: a `page-list` or `landmarks` nav asserts
    // `count(.//ol) = 1`, so both zero and two or more fail it. Reported as a
    // warning, and independent of the missing-`ol` error below - the book in
    // #79 draws both, its landmarks nav having no `ol` at all, which is why
    // "should contain only a single ol" appears next to "missing required
    // element ol" and looks odd.
    if matches!(ty, "page-list" | "landmarks") {
        let ols = nav
            .descendants()
            .filter(|d| d.is_element() && d.tag_name().name() == "ol")
            .count();
        // Only the *zero* case. `count(.//ol) = 1` fails at both ends, but
        // the other end already has an owner: `check_li` reports
        // `navdoc.nav.nested_sublist_not_allowed` per nested sublist. Adding
        // this one unconditionally double-reported a nested landmarks nav -
        // caught by the test below, which is why it asserts counts and not
        // just presence.
        let top_level_ols = children
            .iter()
            .filter(|c| c.tag_name().name() == "ol")
            .count();
        if ols == 0 || top_level_ols > 1 {
            report.push_node(
                RSC_017,
                Severity::Warning,
                format!("the \"{ty}\" nav should contain exactly one ol descendant"),
                path,
                nav,
                "navdoc.nav.not_flat",
                vec![ty.to_string()],
            );
        }
    }
    // A `nav` requires an `ol` (`epub-nav-30.rnc`: `html5.headings.class?,
    // epub.nav.ol`). This used to be `else { return }` - the arm below
    // reports a child that is present and is not an `ol`, so the *absent*
    // case escaped in silence, which is the one shape a user cannot notice
    // (CHANGELOG 0.7.12-0.7.14). Found via #79, where a `<nav><h1>…</h1></nav>`
    // came back VALID here and drew RSC-005 from epubcheck.
    report_stray_text(nav, "navdoc.nav.stray_text", path, report);
    let Some(ol) = children.get(idx) else {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"nav\" is incomplete; it requires an \"ol\" element",
            path,
            nav,
            "navdoc.nav.missing_ol",
            Vec::new(),
        );
        return;
    };
    if ol.tag_name().name() != "ol" {
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"{}\" not allowed here", ol.tag_name().name()),
            path,
            *ol,
            "navdoc.nav.expected_ol",
            vec![ol.tag_name().name().to_string()],
        );
        return;
    }
    // EPUB 3.3 `sec-nav-def-model`: "ol [exactly 1]", and nothing after it.
    report_extra_children(
        &children[idx + 1..],
        "navdoc.nav.unexpected_child",
        path,
        report,
    );
    check_ol(*ol, ty, path, report);
}

/// `landmarks`-specific rules: every entry needs an `epub:type` (reported
/// once per missing occurrence), and no two entries may share both an
/// `epub:type` token and their target resource (reported once per
/// offending entry, confirmed via a real 2-entry-collision fixture
/// expecting exactly 2 findings) - entries with the same type but
/// *different* targets are explicitly valid.
fn check_landmarks(nav: roxmltree::Node, dir: &str, path: &str, report: &mut Report) {
    let mut entries: Vec<(Vec<&str>, String, roxmltree::Node)> = Vec::new();
    for a in nav
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "a")
    {
        match a.attribute((EPUB_NS, "type")) {
            None => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "Missing epub:type attribute on anchor inside \"landmarks\" nav",
                    path,
                    a,
                    "navdoc.landmarks.missing_epub_type",
                    Vec::new(),
                );
            }
            Some(types) => {
                if let Some(href) = a.attr_no_ns("href") {
                    let (path_part, frag) = match href.split_once('#') {
                        Some((p, f)) => (p, Some(f)),
                        None => (href, None),
                    };
                    let resolved = if crate::opf::is_external(path_part) {
                        path_part.to_string()
                    } else {
                        crate::opf::nfc(&crate::opf::resolve(dir, path_part))
                    };
                    let key = match frag {
                        Some(f) => format!("{resolved}#{f}"),
                        None => resolved,
                    };
                    entries.push((types.xml_tokens().collect(), key, a));
                }
            }
        }
    }
    let mut reported = vec![false; entries.len()];
    for i in 0..entries.len() {
        for j in 0..entries.len() {
            if i == j || reported[i] {
                continue;
            }
            let (types_i, key_i, node_i) = &entries[i];
            let (types_j, key_j, _) = &entries[j];
            if key_i == key_j && types_i.iter().any(|t| types_j.contains(t)) {
                reported[i] = true;
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "Another landmark was found with the same epub:type and same reference",
                    path,
                    *node_i,
                    "navdoc.landmarks.duplicate_entry",
                    Vec::new(),
                );
            }
        }
    }
}

/// Entry point, called once for the actual nav document.
///
/// It used to take the manifest map and the fallback map for its own RSC-010
/// on `toc` links. That check was generalised to every hyperlink in #78
/// (`opf.rs`, `opf.content_document.hyperlink_not_content_document`) and the
/// narrower one was left in place, so a nav link to a non-Content-Document
/// drew the finding **twice** — caught by W3C's `pub-foreign_bad-fallback`,
/// where epubcheck reports one and we reported two at the same position.
/// The general site subsumes this one; the parameters left with it.
pub(crate) fn check(doc: &roxmltree::Document, path: &str, dir: &str, report: &mut Report) {
    check_hidden_attrs(doc, path, report);

    let navs: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "nav")
        .collect();

    // `nav-ocurrence` asserts `count(toc) = 1`, which fails at both ends. We
    // had the zero end only, so a nav document with two `toc` navs was
    // accepted here and RSC-005 from epubcheck (#79). The `page-list` and
    // `landmarks` asserts below are `< 2` and so have no zero end to miss.
    if navs.iter().filter(|n| nav_is(**n, "toc")).count() > 1 {
        report.push_node(
            RSC_005,
            Severity::Error,
            "the nav document has more than one \"toc\" nav",
            path,
            doc.root_element(),
            "navdoc.document.multiple_toc",
            Vec::new(),
        );
    }
    if !navs.iter().any(|n| nav_is(*n, "toc")) {
        report.push_node(
            RSC_005,
            Severity::Error,
            "the nav document has no \"toc\" nav",
            path,
            doc.root_element(),
            "navdoc.document.missing_toc",
            Vec::new(),
        );
    }
    let page_lists: Vec<_> = navs.iter().filter(|n| nav_is(**n, "page-list")).collect();
    if let Some(second) = page_lists.get(1) {
        report.push_node(
            RSC_005,
            Severity::Error,
            "Multiple occurrences of the \"page-list\" nav element",
            path,
            **second,
            "navdoc.document.multiple_page_list",
            Vec::new(),
        );
    }
    let landmarks: Vec<_> = navs.iter().filter(|n| nav_is(**n, "landmarks")).collect();
    if let Some(second) = landmarks.get(1) {
        report.push_node(
            RSC_005,
            Severity::Error,
            "Multiple occurrences of the \"landmarks\" nav element",
            path,
            **second,
            "navdoc.document.multiple_landmarks",
            Vec::new(),
        );
    }

    for nav in navs {
        let Some(value) = nav.attribute((EPUB_NS, "type")) else {
            continue; // no epub:type at all - unrestricted content model
        };
        // The type with rules of its own, if one of the tokens is that.
        let ty = ["toc", "page-list", "landmarks"]
            .into_iter()
            .find(|t| nav_is(nav, t))
            .unwrap_or(value);
        check_nav_content_model(nav, ty, path, report);
        // An empty heading of a restricted nav is a warning. EPUB 3.3 § 7.3
        // asks for text in the `a` and `span` only, and HTML says that an
        // element should have content and that this "is not a hard
        // requirement". epubcheck reports RSC-005 on every empty heading of
        // the document, in a nav or not.
        for h in nav.descendants().filter(|n| {
            n.is_element() && matches!(n.tag_name().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
        }) {
            if !has_label_text(h) {
                report.push_node(
                    RSC_017,
                    Severity::Warning,
                    "a heading in a navigation element should contain text",
                    path,
                    h,
                    "navdoc.heading.empty_text",
                    Vec::new(),
                );
            }
        }
        // **The label is the entry's own `a` or `span`,** a child of its `li`.
        // EPUB 3.3 § 7.3: "The child a or span element MUST provide a
        // non-zero-length text label". An empty `span` within a labelled link,
        // for an icon, is not a label; epubcheck reports it.
        let is_label = |n: &roxmltree::Node| {
            n.parent()
                .is_some_and(|p| p.is_element() && p.tag_name().name() == "li")
        };
        for a in nav
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "a")
            .filter(is_label)
        {
            if !has_label_text(a) {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "Anchors within nav elements must contain text",
                    path,
                    a,
                    "navdoc.label.empty_anchor",
                    Vec::new(),
                );
            }
        }
        for span in nav
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "span")
            .filter(is_label)
        {
            if !has_label_text(span) {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "Spans within nav elements must contain text",
                    path,
                    span,
                    "navdoc.label.empty_span",
                    Vec::new(),
                );
            }
        }
        if nav_is(nav, "landmarks") {
            check_landmarks(nav, dir, path, report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = r##"<a href="c.xhtml">x</a>"##;

    fn errors(nav_body: &str) -> usize {
        let xml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="{EPUB_NS}"><head><title>t</title></head><body><nav epub:type="toc">{nav_body}</nav></body></html>"#
        );
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let mut report = Report::new();
        check(&doc, "nav.xhtml", "", &mut report);
        report.messages.iter().filter(|m| m.id == RSC_005).count()
    }

    /// EPUB 3.3 § 7.3 makes the heading optional for every restricted nav.
    #[test]
    fn a_nav_of_another_type_needs_no_heading() {
        let xml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="{EPUB_NS}"><head><title>t</title></head><body><nav epub:type="toc"><ol><li>{A}</li></ol></nav><nav epub:type="lot"><ol><li>{A}</li></ol></nav></body></html>"#
        );
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let mut report = Report::new();
        check(&doc, "nav.xhtml", "", &mut report);
        assert!(report.messages.is_empty(), "{:?}", report.messages);
    }

    #[test]
    fn a_nav_type_is_one_of_a_list_of_tokens() {
        let is = |value: &str| {
            let xml = format!(r#"<nav xmlns:epub="{EPUB_NS}" epub:type="{value}"/>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            nav_is(doc.root_element(), "resource-map")
        };
        assert!(is("resource-map") && is(" resource-map x "));
        assert!(!is("resource-maps") && !is(""));
    }

    /// EPUB 3.3 § 7.3 where epubcheck 5.4.0 is stricter: types as tokens, the
    /// label at any depth or in `title`, and headings without text.
    #[test]
    fn labels_types_and_headings_follow_the_specification() {
        fn found(body: &str) -> Vec<(&'static str, Severity)> {
            let xml = format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="{EPUB_NS}"><head><title>t</title></head><body>{body}</body></html>"#
            );
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let mut report = Report::new();
            check(&doc, "nav.xhtml", "", &mut report);
            report
                .messages
                .iter()
                .map(|m| (m.rule.unwrap(), m.severity))
                .collect()
        }
        let nav = |inside: &str| {
            format!(r#"<nav epub:type="toc"><ol><li><a href="c">{inside}</a></li></ol></nav>"#)
        };
        let ol = format!("<ol><li>{A}</li></ol>");
        for ok in [
            format!(r#"<nav epub:type="toc backmatter">{ol}</nav>"#),
            format!(r#"<nav epub:type=" toc ">{ol}</nav>"#),
            nav(r#"<span><img src="i" alt="x"/></span>"#),
            nav(r#"<span class="icon"></span>x"#),
            r#"<nav epub:type="toc"><ol><li><a href="c" title="x"><img src="i" alt=""/></a></li></ol></nav>"#.to_string(),
            format!(r#"<h2></h2><nav epub:type="toc">{ol}</nav>"#),
            format!(r#"<nav epub:type="toc"><ol hidden="until-found"><li>{A}</li></ol></nav>"#),
        ] {
            assert!(found(&ok).is_empty(), "{ok}: {:?}", found(&ok));
        }
        assert_eq!(
            found(&format!(r#"<nav epub:type="toc"><h1></h1>{ol}</nav>"#)),
            [("navdoc.heading.empty_text", Severity::Warning)]
        );
        let empty = [("navdoc.label.empty_anchor", Severity::Error)];
        assert_eq!(found(&nav(r#"<span><img src="i" alt=""/></span>"#)), empty);
        // A title with no embedded content is no label.
        assert_eq!(
            found(r#"<nav epub:type="toc"><ol><li><a href="c" title="x"></a></li></ol></nav>"#),
            empty
        );
        assert_eq!(
            found(&format!(
                r#"<nav epub:type="toc">{ol}</nav><nav epub:type="toc lot">{ol}</nav>"#
            )),
            [("navdoc.document.multiple_toc", Severity::Error)]
        );
    }

    /// EPUB 3.3 `sec-nav-def-model`: a nav is one optional heading then
    /// exactly one `ol`, and a `li` one label then at most one `ol`, with no
    /// text of their own. Each shape's count is epubcheck 5.4.0's.
    #[test]
    fn nav_and_li_content_models_are_closed() {
        let ol = format!("<ol><li>{A}</li></ol>");
        assert_eq!(errors(&ol), 0);
        assert_eq!(errors(&format!("<h1>t</h1>{ol}")), 0);
        assert_eq!(errors(&format!("<ol><li>{A}{ol}</li></ol>")), 0);
        for body in [
            format!("{ol}{ol}"),
            format!("{ol}<h1>t</h1>"),
            format!("{ol}<p>x</p>"),
            format!("x{ol}"),
            format!("{ol}x"),
            format!("<h1>t</h1>x{ol}"),
            format!("<ol><li>{A}{A}</li></ol>"),
            format!("<ol><li>{A}<p>x</p></li></ol>"),
            format!("<ol><li>{A}{ol}{ol}</li></ol>"),
            format!("<ol><li>{A}{ol}{A}</li></ol>"),
            format!("<ol><li>{A}x</li></ol>"),
            format!("<ol><li>x{A}</li></ol>"),
            format!("<ol><li>{A}<ol><li>{A}{A}</li></ol></li></ol>"),
        ] {
            assert_eq!(errors(&body), 1, "{body}");
        }
    }
}
