//! EPUB 2: what in a style sheet is outside CSS2, as CSS-008 errors.
//!
//! **The clause chain.** OPF 2.0.1 § 1.4.1.2: each file whose manifest entry
//! names an OPS Core Media Type "conforms as defined for those MIME media
//! types". OPS 2.0.1 § 1.3.7 gives `text/css` as "CSS 2.0". CSS2 § 3.1: "A
//! valid CSS2 style sheet must be written according to the grammar of CSS2.
//! Furthermore, it must contain only at-rules, property names, and property
//! values defined in this specification." The grammar is Appendix D, the
//! names and values Appendices F and G (with the 2003 errata's Known Errors).
//! styloria's `css2_departures` reads all of that; this module only words it.
//!
//! **Where.** Manifest style sheets, and `<style>`, whose `type` OPS § 2.3.8
//! requires to be `text/css`, which § 1.3.7 makes CSS 2.0. Not `style=""`:
//! no clause gives the attribute a CSS level, so it keeps its syntax checks
//! only (`css::check_style_attribute`).
//!
//! **OPS's own CSS is valid too.** OPS 2.0.1 § 1.3.5: "A few additional
//! properties and values have been added to support page layout, headers,
//! and footers. These, taken together, constitute the OPS CSS 2.0 required
//! subset." § 3.3 underlines them: `display: oeb-page-head` and
//! `oeb-page-foot` (note 6), and the property `oeb-column-number` (note 13).
//! A valid OPS `text/css` sheet is CSS2 plus these (epub-test-books #951,
//! #952). Their values are not checked here: a wrong `oeb-column-number`
//! value goes unreported, a gap and not a false finding.
//!
//! **Not in EPUB 3.** EPUB 3.3 asks for CSS as defined today, and a construct
//! CSS2 lacks is CSS there.
//!
//! **One finding per fact.** A finding is one construct, and the same fact
//! in one file is said once: the same rule key with the same `params` (a
//! property name, a value, a selector piece) is reported at its first place
//! only. What another check already reports is left to it: a rule inside a
//! rule, an at-rule CSS allows only at the top level, a declaration with no
//! value, and a selector styloria could not parse. With `--advisory`, the
//! ADV finding on the same construct is dropped (see `css::check_in`).
//!
//! **Rule keys**, so a repairer can tell a safe deletion from an unsafe one
//! (epubsana, 2026-12-09):
//!
//! | key | what | `params` |
//! |---|---|---|
//! | `css.css2.at_rule` | an at-rule CSS2 does not have (`@supports`) | name |
//! | `css.css2.at_rule_misplaced` | a CSS2 at-rule where CSS2 has no place for it | name |
//! | `css.css2.at_rule_prelude` | a CSS2 at-rule's prelude outside its grammar | name, prelude |
//! | `css.css2.namespace` | `@namespace` | prefix (`""` for a default namespace), `used` or `unused` |
//! | `css.css2.media_query` | a media query where CSS2 takes a media type | the query |
//! | `css.css2.nested_rule` | a rule inside `@page` | its prelude |
//! | `css.css2.declaration_in_media` | a declaration directly in `@media` | property |
//! | `css.css2.property.later` | a property (or `@font-face` descriptor) a later CSS level defines, or a custom property | name |
//! | `css.css2.property.undefined` | a name no CSS level defines | name |
//! | `css.css2.property.vendor_prefixed` | a vendor-prefixed name | name, prefix |
//! | `css.css2.value` | a value outside CSS2's grammar for its property | property, value, and the at-rule when in one |
//! | `css.css2.selector` | a piece of a selector outside Appendix D | the piece, its kind |

use styloria::{
    Css2DepartureKind, PropertyDeparture, Rule, SelectorDeparture, Span, Stylesheet, SyntaxError,
    UnknownValue, ValueCheck,
};

use crate::css::CssOrigin;
use crate::ids::CSS_008;
use crate::report::{Report, Severity};

/// What every EPUB 2 sentence ends with.
const WHY: &str = "EPUB 2 style sheets must be valid CSS2";

/// Which part of a construct a finding is about, so the advisory pass drops
/// its own finding only on the same fact: ADV-001 on a name CSS-008 already
/// reports, not ADV-001 on a name whose value CSS-008 reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Name,
    Value,
    AtRule,
    Other,
}

/// Report what `sheet` holds outside CSS2, and return each construct outside
/// it (reported here or left to another check) with the part it is about, so
/// the advisory pass can drop its own finding on the same one.
///
/// `quiet` is the stylesheet walk's: rules and swallowed text another
/// finding already answers for. `syntax_errors` are styloria's for the
/// same text.
pub(crate) fn report(
    sheet: &Stylesheet,
    css: &str,
    css_path: &str,
    origin: CssOrigin,
    syntax_errors: &[SyntaxError],
    quiet: &[Span],
    report: &mut Report,
) -> Vec<(Part, Span)> {
    let within = |s: Span, outer: Span| outer.start <= s.start && s.start < outer.end;
    let overlaps = |a: Span, b: Span| a.start < b.end && b.start < a.end;
    let top_level: Vec<Span> = sheet.rules.iter().map(|r| r.span).collect();
    // The top-level at-rules whose blocks hold declarations, so a value or a
    // name can be told as `@page`'s or `@font-face`'s.
    let blocks: Vec<(Span, String)> = sheet
        .rules
        .iter()
        .filter_map(|r| match &r.node {
            Rule::At(a)
                if a.name.eq_ignore_ascii_case("page")
                    || a.name.eq_ignore_ascii_case("font-face") =>
            {
                Some((r.span, a.name.to_ascii_lowercase()))
            }
            _ => None,
        })
        .collect();
    let at_rule_of = |s: Span| {
        blocks
            .iter()
            .find(|(b, _)| within(s, *b))
            .map(|(_, n)| n.as_str())
    };

    let mut spans = Vec::new();
    for d in styloria::css2_departures(sheet) {
        let span = d.span;
        let part = match &d.kind {
            Css2DepartureKind::Property { .. } => Part::Name,
            Css2DepartureKind::Value { .. } => Part::Value,
            Css2DepartureKind::AtRule { .. }
            | Css2DepartureKind::MisplacedAtRule { .. }
            | Css2DepartureKind::Namespace { .. } => Part::AtRule,
            _ => Part::Other,
        };
        if quiet.iter().any(|q| within(span, *q)) {
            spans.push((part, span));
            continue;
        }
        let source = css.get(span.start..span.end).unwrap_or_default();
        let shown = crate::css::quote_css(source).unwrap_or_else(|| source.to_string());
        let finding: Option<(&'static str, String, Vec<String>)> = match d.kind {
            // `@charset`, `@import` and `@namespace` inside a block are
            // CSS-008 already (`css.stylesheet.misplaced_at_rule`).
            Css2DepartureKind::AtRule { name } | Css2DepartureKind::MisplacedAtRule { name }
                if !top_level.contains(&span)
                    && ["charset", "import", "namespace"]
                        .iter()
                        .any(|n| name.eq_ignore_ascii_case(n)) =>
            {
                None
            }
            Css2DepartureKind::AtRule { name } => Some((
                "css.css2.at_rule",
                format!("'@{name}' is not a CSS2 at-rule: {WHY}"),
                vec![name],
            )),
            Css2DepartureKind::MisplacedAtRule { name } => Some((
                "css.css2.at_rule_misplaced",
                format!("CSS2's grammar has no place for '@{name}' here: {WHY}"),
                vec![name],
            )),
            Css2DepartureKind::AtRulePrelude { name } => Some((
                "css.css2.at_rule_prelude",
                format!("'{shown}' is not what CSS2's grammar takes after '@{name}': {WHY}"),
                vec![name, source.to_string()],
            )),
            Css2DepartureKind::Namespace { prefix, used } => {
                let state = if used { "used" } else { "unused" };
                let text = match (&prefix, used) {
                    (Some(p), false) => format!(
                        "'@namespace' is not a CSS2 at-rule, and no selector in this style \
                         sheet uses its prefix '{p}': {WHY}"
                    ),
                    _ => format!("'@namespace' is not a CSS2 at-rule: {WHY}"),
                };
                Some((
                    "css.css2.namespace",
                    text,
                    vec![prefix.unwrap_or_default(), state.to_string()],
                ))
            }
            Css2DepartureKind::MediaQuery => Some((
                "css.css2.media_query",
                format!("'{shown}' is a media query, and CSS2 takes a media type alone: {WHY}"),
                vec![source.to_string()],
            )),
            // A rule inside a style rule or `@font-face` is CSS-008 already
            // (`quiet` covers it); inside `@page` it is not.
            Css2DepartureKind::NestedRule => {
                let prelude = source.split('{').next().unwrap_or_default().trim();
                let quoted = crate::css::quote_css(prelude).unwrap_or_default();
                Some((
                    "css.css2.nested_rule",
                    format!("CSS2 has no rule '{quoted}' inside another rule: {WHY}"),
                    vec![prelude.to_string()],
                ))
            }
            Css2DepartureKind::MisplacedDeclaration => {
                let property = source.split(':').next().unwrap_or_default().trim();
                Some((
                    "css.css2.declaration_in_media",
                    format!(
                        "'{property}' is a declaration directly in '@media', whose block \
                         holds rule sets only in CSS2: {WHY}"
                    ),
                    vec![property.to_string()],
                ))
            }
            Css2DepartureKind::Property { name, .. } if is_ops_property(&name) => None,
            Css2DepartureKind::Value { property } if is_ops_value(&property, source) => None,
            Css2DepartureKind::Property { name, why } => {
                let what = match at_rule_of(span) {
                    Some("font-face") => "@font-face descriptor",
                    _ => "property",
                };
                Some(match why {
                    PropertyDeparture::VendorPrefixed { prefix } => (
                        "css.css2.property.vendor_prefixed",
                        format!(
                            "'{name}' is vendor-prefixed ('{prefix}'), and a CSS2 name cannot \
                             start with '-': {WHY}"
                        ),
                        vec![name, prefix],
                    ),
                    PropertyDeparture::Custom => (
                        "css.css2.property.later",
                        format!("'{name}' is a custom property, which CSS2 does not have: {WHY}"),
                        vec![name],
                    ),
                    // styloria's table of today's CSS tells a later level's
                    // name from one no level defines.
                    PropertyDeparture::Undefined if is_unknown(&name, what != "property") => (
                        "css.css2.property.undefined",
                        format!("'{name}' is not a {what} any CSS level defines: {WHY}"),
                        vec![name],
                    ),
                    PropertyDeparture::Undefined => (
                        "css.css2.property.later",
                        format!("'{name}' is not a CSS2 {what}: {WHY}"),
                        vec![name],
                    ),
                })
            }
            // A declaration with no value is CSS-008 already
            // (`css.declaration.missing_value`): styloria places this one on
            // the name.
            Css2DepartureKind::Value { property } if source.eq_ignore_ascii_case(&property) => None,
            Css2DepartureKind::Value { property } => {
                let at_rule = at_rule_of(span);
                let place = at_rule.map_or(String::new(), |a| format!(" in @{a}"));
                let mut params = vec![property.clone(), source.to_string()];
                params.extend(at_rule.map(str::to_string));
                Some((
                    "css.css2.value",
                    format!("'{shown}' is not a CSS2 value for '{property}'{place}: {WHY}"),
                    params,
                ))
            }
            // A selector styloria could not parse is CSS-008 (or an
            // advisory) already.
            Css2DepartureKind::Selector(_)
                if syntax_errors.iter().any(|e| overlaps(e.span, span)) =>
            {
                None
            }
            Css2DepartureKind::Selector(kind) => {
                let (slug, why) = selector_kind(&kind);
                Some((
                    "css.css2.selector",
                    format!("'{shown}' is not CSS2 selector syntax ({why}): {WHY}"),
                    vec![source.to_string(), slug.to_string()],
                ))
            }
        };
        spans.push((part, span));
        let Some((rule, text, params)) = finding else {
            continue;
        };
        let seen = report.messages.iter().any(|m| {
            m.id == CSS_008
                && m.rule == Some(rule)
                && m.location.as_deref() == Some(css_path)
                && m.params == params
        });
        if seen {
            continue;
        }
        report.push_full(
            CSS_008,
            Severity::Error,
            text,
            css_path,
            origin.position(css, span.start),
            rule,
            params,
        );
    }
    ops_font_descriptors(sheet, css, css_path, origin, quiet, &mut spans, report);
    spans
}

/// SPEC-012: OPS 2.0.1 § 3.4 lists six `@font-face` descriptors and says
/// "For portability, authors must not use any other descriptors"
/// (epub-test-books `font-face-unicode-range`). A name CSS2 lacks is
/// CSS-008 above already, so this reports only a CSS2 descriptor outside
/// the six (`unicode-range`, `panose-1`, …), once per name and file, in an
/// `@font-face` wherever it sits. epubcheck 5.4.0 does not check it.
fn ops_font_descriptors(
    sheet: &Stylesheet,
    css: &str,
    css_path: &str,
    origin: CssOrigin,
    quiet: &[Span],
    spans: &mut Vec<(Part, Span)>,
    report: &mut Report,
) {
    fn font_faces<'s, 'a>(rules: Vec<&'s Rule<'a>>, out: &mut Vec<&'s styloria::Block<'a>>) {
        for r in rules {
            let Rule::At(a) = r else { continue };
            let Some(block) = &a.block else { continue };
            if a.name.eq_ignore_ascii_case("font-face") {
                out.push(block);
            } else {
                let inner = block
                    .node
                    .iter()
                    .filter_map(|i| match i {
                        styloria::BlockItem::Rule(r) => Some(&r.node),
                        _ => None,
                    })
                    .collect();
                font_faces(inner, out);
            }
        }
    }
    let mut blocks = Vec::new();
    font_faces(sheet.rules.iter().map(|r| &r.node).collect(), &mut blocks);
    for d in blocks
        .iter()
        .flat_map(|b| b.node.iter())
        .filter_map(|i| match i {
            styloria::BlockItem::Declaration(d) => Some(d),
            _ => None,
        })
    {
        let name = d.node.name.to_ascii_lowercase();
        let at = d.node.name_span;
        let end = at.end.max(at.start + 1);
        if crate::css::OPS_FONT_DESCRIPTORS.contains(&name.as_str())
            || quiet
                .iter()
                .any(|q| q.start <= at.start && at.start < q.end)
            || spans
                .iter()
                .any(|(p, s)| *p == Part::Name && s.start < end && at.start < s.end)
        {
            continue;
        }
        spans.push((Part::Name, at));
        let params = vec![name.clone()];
        let seen = report.messages.iter().any(|m| {
            m.id == crate::ids::SPEC_012
                && m.location.as_deref() == Some(css_path)
                && m.params == params
        });
        if seen {
            continue;
        }
        report.push_full(
            crate::ids::SPEC_012,
            Severity::Error,
            format!(
                "'{name}' is a CSS2 @font-face descriptor, but OPS 2.0.1 §3.4 allows only \
                 font-family, font-style, font-variant, font-weight, font-size and src"
            ),
            css_path,
            origin.position(css, at.start),
            "css.css2.font_face_descriptor",
            params,
        );
    }
}

/// OPS 2.0.1 § 3.3's own property (note 13).
pub(crate) fn is_ops_property(name: &str) -> bool {
    name.eq_ignore_ascii_case("oeb-column-number")
}

/// OPS 2.0.1 § 3.3's own values (note 6): `display: oeb-page-head` and
/// `display: oeb-page-foot`.
pub(crate) fn is_ops_value(property: &str, value: &str) -> bool {
    let value = value.trim();
    property.eq_ignore_ascii_case("display")
        && (value.eq_ignore_ascii_case("oeb-page-head")
            || value.eq_ignore_ascii_case("oeb-page-foot"))
}

/// Whether an advisory diagnostic is about a fact a CSS-008 here already
/// states: the same part of an overlapping construct.
pub(crate) fn covers(found: &[(Part, Span)], d: &styloria::Diagnostic) -> bool {
    let part = match d.kind {
        styloria::DiagnosticKind::UnknownProperty { .. }
        | styloria::DiagnosticKind::UnknownDescriptor { .. } => Part::Name,
        styloria::DiagnosticKind::InvalidValue { .. } => Part::Value,
        styloria::DiagnosticKind::UnknownAtRule | styloria::DiagnosticKind::MisplacedAtRule => {
            Part::AtRule
        }
        _ => return false,
    };
    let end = d.span.end.max(d.span.start + 1);
    found
        .iter()
        .any(|(p, s)| *p == part && s.start < end && d.span.start < s.end)
}

/// Whether no CSS level styloria knows defines `name`, as a property or as
/// an `@font-face` descriptor.
fn is_unknown(name: &str, descriptor: bool) -> bool {
    let check = if descriptor {
        styloria::check_descriptor("font-face", name, &[])
    } else {
        styloria::check_value(name, &[])
    };
    matches!(check, ValueCheck::Unknown(UnknownValue::UnknownProperty))
}

/// A selector departure's `params` slug and what the message says of it.
fn selector_kind(kind: &SelectorDeparture) -> (&'static str, &'static str) {
    match kind {
        SelectorDeparture::PseudoElement => (
            "pseudo_element",
            "CSS2 writes a pseudo-element with one colon",
        ),
        SelectorDeparture::Combinator => (
            "combinator",
            "CSS2's combinators are whitespace, '>' and '+'",
        ),
        SelectorDeparture::AttributeOperator => (
            "attribute_operator",
            "CSS2's attribute operators are '=', '~=' and '|='",
        ),
        SelectorDeparture::AttributeFlag => ("attribute_flag", "CSS2 has no attribute case flag"),
        SelectorDeparture::AttributeValue => (
            "attribute_value",
            "CSS2 takes an identifier or a string as an attribute value",
        ),
        SelectorDeparture::Namespace => ("namespace", "CSS2 selectors have no namespace"),
        SelectorDeparture::FunctionalPseudoClass => (
            "functional_pseudo_class",
            "CSS2's functional pseudo-classes take one identifier",
        ),
        SelectorDeparture::Nesting => ("nesting", "CSS2 has no nesting selector"),
        SelectorDeparture::Identifier => ("identifier", "a CSS2 identifier cannot start with '-'"),
        SelectorDeparture::Other => ("other", "CSS2's selector grammar does not take it"),
    }
}

#[cfg(test)]
mod tests {
    use crate::report::Report;

    /// Every EPUB 2 CSS-008 a stylesheet gets, as `(rule, params)`.
    fn css2(css: &str, advisory: bool) -> (Vec<(String, Vec<String>)>, Report) {
        let mut r = Report::new();
        crate::css::check_without_book(css, "s.css", advisory, false, &mut r);
        let got = r
            .messages
            .iter()
            .filter(|m| m.rule.is_some_and(|k| k.starts_with("css.css2.")))
            .map(|m| (m.rule.unwrap().to_string(), m.params.clone()))
            .collect();
        (got, r)
    }

    fn keys(css: &str) -> Vec<(String, Vec<String>)> {
        css2(css, false).0
    }

    fn k(rule: &str, params: &[&str]) -> (String, Vec<String>) {
        (
            rule.to_string(),
            params.iter().map(|p| p.to_string()).collect(),
        )
    }

    #[test]
    fn epub3_gets_none_of_it() {
        let mut r = Report::new();
        crate::css::check_without_book(
            "@namespace h url(x); p { hyphens: auto }",
            "s.css",
            false,
            true,
            &mut r,
        );
        assert!(
            r.messages
                .iter()
                .all(|m| !m.rule.is_some_and(|k| k.starts_with("css.css2.")))
        );
    }

    #[test]
    fn valid_css2_says_nothing() {
        let css = "@charset \"utf-8\";\n@import url(a.css) screen, print;\n\
                   @media print { p { margin: 0 } }\n@page :first { margin: 1in }\n\
                   p:first-child:last-child, a:hover, ._idGenParaOverride-1, #1abc \
                   { color: #fff; font: 12pt/1.2 serif; border: 1px solid transparent }\n\
                   :not(p) { } li:nth-child(odd) { } :lang(en) { }";
        assert_eq!(keys(css), vec![]);
    }

    #[test]
    fn the_calibre_namespace_says_whether_its_prefix_is_used() {
        assert_eq!(
            keys("@namespace h \"http://www.w3.org/1999/xhtml\";\np { margin: 0 }"),
            vec![k("css.css2.namespace", &["h", "unused"])]
        );
        let got = keys("@namespace h \"http://www.w3.org/1999/xhtml\";\nh|p { margin: 0 }");
        assert_eq!(got[0], k("css.css2.namespace", &["h", "used"]));
        // `h|p` is outside CSS2's selector too.
        assert_eq!(got[1], k("css.css2.selector", &["h|p", "namespace"]));
        assert_eq!(
            keys("@namespace url(http://www.w3.org/1999/xhtml);"),
            vec![k("css.css2.namespace", &["", "used"])]
        );
    }

    #[test]
    fn property_names_split_three_ways() {
        assert_eq!(
            keys(
                "p { hyphens: auto; -webkit-hyphens: auto; mso-bidi-font-size: 1pt; \
                 adobe-hyphenate: none; --x: 1 }"
            ),
            vec![
                k("css.css2.property.later", &["hyphens"]),
                k(
                    "css.css2.property.vendor_prefixed",
                    &["-webkit-hyphens", "-webkit-"]
                ),
                k("css.css2.property.undefined", &["mso-bidi-font-size"]),
                k("css.css2.property.undefined", &["adobe-hyphenate"]),
                k("css.css2.property.later", &["--x"]),
            ]
        );
    }

    #[test]
    fn the_same_fact_is_said_once_per_file() {
        let (got, r) = css2(
            "p { -webkit-hyphens: auto }\nh1 { -webkit-hyphens: none }\ndiv { width: 1rem }\n\
             span { width: 1rem } em { width: 2rem }",
            false,
        );
        assert_eq!(
            got,
            vec![
                k(
                    "css.css2.property.vendor_prefixed",
                    &["-webkit-hyphens", "-webkit-"]
                ),
                k("css.css2.value", &["width", "1rem"]),
                k("css.css2.value", &["width", "2rem"]),
            ]
        );
        // At the first place.
        assert_eq!(r.messages[0].position.map(|p| p.line), Some(1));
    }

    #[test]
    fn values_name_their_at_rule() {
        assert_eq!(
            keys("@page { margin: 0.5em }\np { margin: 0.5em }"),
            vec![k("css.css2.value", &["margin", "0.5em", "page"])]
        );
        assert_eq!(
            keys("p { width: calc(100% - 1em); color: #ff000080; display: initial }"),
            vec![
                k("css.css2.value", &["width", "calc(100% - 1em)"]),
                k("css.css2.value", &["color", "#ff000080"]),
                k("css.css2.value", &["display", "initial"]),
            ]
        );
    }

    #[test]
    fn at_rules_and_media_queries() {
        assert_eq!(
            keys("@supports (display: flex) { p { margin: 0 } }"),
            vec![k("css.css2.at_rule", &["supports"])]
        );
        assert_eq!(
            keys("p { margin: 0 }\n@import url(a.css);"),
            vec![k("css.css2.at_rule_misplaced", &["import"])]
        );
        assert_eq!(
            keys("@media screen and (max-width: 600px) { p { margin: 0 } }"),
            vec![k(
                "css.css2.media_query",
                &["screen and (max-width: 600px)"]
            )]
        );
        assert_eq!(
            keys("@media print { margin: 0 }"),
            vec![k("css.css2.declaration_in_media", &["margin"])]
        );
    }

    #[test]
    fn selectors_outside_appendix_d() {
        assert_eq!(
            keys("p ~ p { } p::before { } a[href^=\"http\"] { } :not(.a) { } li:nth-child(2n) { }"),
            vec![
                k("css.css2.selector", &["~", "combinator"]),
                k("css.css2.selector", &["::before", "pseudo_element"]),
                k("css.css2.selector", &["^=", "attribute_operator"]),
                k(
                    "css.css2.selector",
                    &[":not(.a)", "functional_pseudo_class"]
                ),
                k(
                    "css.css2.selector",
                    &[":nth-child(2n)", "functional_pseudo_class"]
                ),
            ]
        );
    }

    /// What another check already reports is not said again.
    #[test]
    fn no_second_finding_for_what_is_reported_already() {
        let mut r = Report::new();
        crate::css::check_without_book(
            "p { color: ; span { margin: 0 } }\n@media print { @import url(a.css); }",
            "s.css",
            false,
            false,
            &mut r,
        );
        let rules: Vec<_> = r.messages.iter().filter_map(|m| m.rule).collect();
        assert!(
            rules.contains(&"css.declaration.missing_value"),
            "{rules:?}"
        );
        assert!(rules.contains(&"css.declaration.nested_rule"), "{rules:?}");
        assert!(
            rules.contains(&"css.stylesheet.misplaced_at_rule"),
            "{rules:?}"
        );
        assert!(
            !rules.iter().any(|k| k.starts_with("css.css2.")),
            "{rules:?}"
        );
    }

    /// With `--advisory`, the ADV finding on the same construct goes.
    #[test]
    fn advisory_does_not_repeat_it() {
        let (got, r) = css2("p { tab-stops: 1in } @foo { }", true);
        assert_eq!(
            got,
            vec![
                k("css.css2.property.undefined", &["tab-stops"]),
                k("css.css2.at_rule", &["foo"]),
            ]
        );
        assert!(
            r.messages.iter().all(|m| !m.id.starts_with("ADV-")),
            "{:?}",
            r.messages
                .iter()
                .map(|m| (m.id, &m.text))
                .collect::<Vec<_>>()
        );
    }

    /// OPS 2.0.1 § 3.3 adds three to CSS2 (epub-test-books #951, #952), and
    /// the advisory on them goes too in EPUB 2.
    #[test]
    fn ops_own_css_is_valid() {
        let css = "p { display: oeb-page-head } div { display: OEB-PAGE-FOOT } \
                   body { oeb-column-number: 2 }";
        let (got, r) = css2(css, true);
        assert_eq!(got, vec![]);
        assert!(r.messages.is_empty(), "{:?}", r.messages);
        // In EPUB 3 they are not OPS's, and the advisory stays.
        let mut r = Report::new();
        crate::css::check_without_book(css, "s.css", true, true, &mut r);
        assert!(
            r.messages.iter().any(|m| m.id == "ADV-001"),
            "{:?}",
            r.messages
        );
    }

    #[test]
    fn an_oeb1_style_element_is_not_css2() {
        let doc = roxmltree::Document::parse(
            "<r><style type='text/x-oeb1-css'/><style type='text/css'/><style/>\
             <style type='Text/CSS; charset=utf-8'/></r>",
        )
        .unwrap();
        let got: Vec<bool> = doc
            .descendants()
            .filter(|n| n.has_tag_name("style"))
            .map(crate::css::style_is_css2)
            .collect();
        assert_eq!(got, [false, true, true, true]);
    }

    #[test]
    fn an_epub2_style_attribute_keeps_its_syntax_checks_only() {
        let mut r = Report::new();
        crate::css::check_style_attribute(
            "hyphens: auto; width: 1rem",
            "a.xhtml",
            false,
            false,
            &mut r,
        );
        assert!(r.messages.is_empty(), "{:?}", r.messages);
    }
}
