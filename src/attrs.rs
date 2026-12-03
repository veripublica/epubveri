//! HTML's rules for attributes that a grammar cannot hold (EPUB 3 only), outside
//! form controls, which are in `forms.rs`: dates, and what depends on another
//! attribute or element. The values that stand alone are typed in
//! `schemas/xhtml.rng`.
//!
//! Read from the HTML Standard on 2026-12-03. What epubcheck 5.4.0 does not
//! check, or rejects although HTML allows it, is listed in `AGENTS.md`.
//!
//! Not checked: a `rel` without `href`, which RDFa allows, and a `rel` keyword on
//! an element its section does not name, as only a non-normative table forbids
//! that. `integrity` is any text.

use std::collections::HashSet;

use crate::attr_values::{
    Srcset, is_custom_element_name, is_media_query_list, is_permissions_policy,
    is_source_size_list, sizes_begin_with_auto, srcset,
};
use crate::forms::{Check, Node, date, date_time, digits, month, time, week, year};
use crate::htm::is_html;
use crate::opf::is_script_media_type;
use crate::report::Report;
use crate::rng::datatype::{html_float, is_mime_type};
use crate::xmlext::{NodeExt, XmlTokens};

pub(crate) fn check(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    let mut open_groups = HashSet::new();
    let mut focused = HashSet::new();
    let mut c = Check { path, report };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let name = n.tag_name().name();
        if !is_html(&n, name) {
            continue;
        }
        c.no_aria(n);
        if n.has_attr_no_ns("autofocus") && !focused.insert(autofocus_scope(n).id()) {
            c.attr_error(
                n,
                "autofocus",
                "only one element in a document, \"dialog\" or popover may have the \"autofocus\" attribute".into(),
                "htm.autofocus.more_than_one",
                &[],
            );
        }
        if n.attr_no_ns("is")
            .is_some_and(|v| !is_custom_element_name(v))
        {
            c.bad_value(
                n,
                "is",
                "the name of a custom element: lower case, with a hyphen, such as \"plastic-button\"",
                "htm.is.custom_element_name",
            );
        }
        if matches!(name, "link" | "meta" | "source" | "style")
            && n.attr_no_ns("media")
                .is_some_and(|v| !is_media_query_list(v))
        {
            c.bad_value(
                n,
                "media",
                "media queries separated by commas, such as \"print, (min-width: 30em)\"",
                "htm.media.query",
            );
        }
        if matches!(name, "a" | "area" | "form" | "link") {
            c.rel(n);
        }
        if n.has_attr_no_ns("itemprop") {
            let needs = match name {
                "a" | "area" => "href",
                "audio" | "embed" | "iframe" | "video" => "src",
                _ => "",
            };
            if !needs.is_empty() && !n.has_attr_no_ns(needs) {
                c.not_allowed(n, "itemprop", &format!("a \"{name}\" without \"{needs}\""));
            }
        }
        match name {
            "time" => c.time(n),
            "ins" | "del" => {
                if n.attr_no_ns("datetime")
                    .is_some_and(|v| date(v).is_none() && global_date_time(v).is_none())
                {
                    c.bad_value(
                        n,
                        "datetime",
                        "a date such as \"2026-01-31\", or a date and time with a time zone such as \"2026-01-31T10:00Z\"",
                        "htm.edit.datetime",
                    );
                }
            }
            "area" => c.area(n),
            "a" if !n.has_attr_no_ns("href") => {
                for attr in [
                    "target",
                    "download",
                    "ping",
                    "hreflang",
                    "type",
                    "referrerpolicy",
                ] {
                    if n.has_attr_no_ns(attr) {
                        c.not_allowed(n, attr, "an \"a\" without \"href\"");
                    }
                }
            }
            "track" => c.track(n),
            "audio" | "video" => c.tracks(n),
            "script" => c.script(n),
            "link" => c.link(n),
            "meta" => c.meta(n),
            "iframe" => {
                c.sandbox(n);
                if n.attr_no_ns("allow")
                    .is_some_and(|v| !is_permissions_policy(v))
                {
                    c.bad_value(
                        n,
                        "allow",
                        "features separated by \";\", each once, such as \"fullscreen; camera 'self'\"",
                        "htm.iframe.allow",
                    );
                }
            }
            "source" if n.parent().is_some_and(|p| is_html(&p, "picture")) => {
                let image = n.next_siblings().find(|s| is_html(s, "img"));
                let auto = image.is_some_and(allows_auto_sizes);
                c.image_set(n, "srcset", "sizes", auto, auto);
            }
            "style" => c.unique_tokens(n, "blocking"),
            "img" => {
                c.image_set(n, "srcset", "sizes", allows_auto_sizes(n), false);
                if n.has_attr_no_ns("controls") && n.attr_no_ns("alt").is_none_or(str::is_empty) {
                    c.not_allowed(
                        n,
                        "controls",
                        "an \"img\" without alternative text in \"alt\"",
                    );
                }
            }
            "dialog" if n.has_attr_no_ns("tabindex") => {
                c.not_allowed(n, "tabindex", "a \"dialog\"");
            }
            "details" if n.has_attr_no_ns("open") => {
                if let Some(group) = n.attr_no_ns("name")
                    && !group.is_empty()
                    && !open_groups.insert(group)
                {
                    c.attr_error(
                        n,
                        "open",
                        format!(
                            "only one \"details\" named \"{group}\" may have the \"open\" attribute"
                        ),
                        "htm.details.more_than_one_open",
                        &[group],
                    );
                }
            }
            _ => {}
        }
    }
}

const ICON: [&str; 2] = ["icon", "apple-touch-icon"];

/// The attributes of a `link` that only some link types use.
const LINK_ATTRIBUTES: [(&str, &[&str]); 5] = [
    ("as", &["preload", "modulepreload"]),
    ("blocking", &["stylesheet", "expect"]),
    ("color", &["mask-icon"]),
    ("disabled", &["stylesheet"]),
    ("integrity", &["stylesheet", "preload", "modulepreload"]),
];

/// The link types HTML marks as "body-ok".
const BODY_OK: [&str; 7] = [
    "dns-prefetch",
    "modulepreload",
    "pingback",
    "preconnect",
    "prefetch",
    "preload",
    "stylesheet",
];

const PRELOAD: [&str; 6] = ["fetch", "font", "image", "script", "style", "track"];

impl Check<'_> {
    /// An attribute HTML says must not be specified there.
    fn not_allowed(&mut self, n: Node, attr: &str, place: &str) {
        self.attr_error(
            n,
            attr,
            format!("attribute \"{attr}\" must not be used on {place}"),
            "htm.attribute.not_for_element",
            &[n.tag_name().name(), attr],
        );
    }

    /// ARIA in HTML gives these elements no `aria-*` attributes, and a line
    /// break `aria-hidden` alone. Their roles are `htm::check_role_placement`'s.
    fn no_aria(&mut self, n: Node) {
        let name = n.tag_name().name();
        let hidden = matches!(name, "br" | "wbr");
        if !hidden && !matches!(name, "link" | "meta") {
            return;
        }
        for a in n.attributes() {
            if a.namespace().is_none()
                && a.name().starts_with("aria-")
                && !(hidden && a.name() == "aria-hidden")
            {
                self.not_allowed(n, a.name(), &format!("a \"{name}\""));
            }
        }
    }

    fn meta(&mut self, n: Node) {
        if n.has_attr_no_ns("media")
            && !n
                .attr_no_ns("name")
                .is_some_and(|v| v.eq_ignore_ascii_case("theme-color"))
        {
            self.not_allowed(n, "media", "a \"meta\" whose name is not \"theme-color\"");
        }
        let in_head = n.ancestors().any(|a| is_html(&a, "head"));
        if !in_head
            && !n.ancestors().any(|a| is_html(&a, "template"))
            && !n.has_attr_no_ns("itemprop")
            && !n.has_attr_no_ns("property")
            && n.has_attr_no_ns("content")
            && !["name", "http-equiv", "charset"]
                .iter()
                .any(|a| n.has_attr_no_ns(a))
        {
            self.error(
                n,
                "a \"meta\" in the body must have an \"itemprop\" or \"property\" attribute",
                "htm.meta.in_body",
                &[],
            );
        }
    }

    /// For an attribute that holds a set of unique keywords in any letter case.
    fn unique_tokens(&mut self, n: Node, attr: &str) {
        let mut seen = HashSet::new();
        let value = n.attr_no_ns(attr).unwrap_or_default().to_ascii_lowercase();
        if let Some(twice) = value.xml_tokens().find(|t| !seen.insert(*t)) {
            self.attr_error(
                n,
                attr,
                format!("attribute \"{attr}\" names \"{twice}\" more than once"),
                "htm.attribute.repeated_keyword",
                &[attr, twice],
            );
        }
    }

    /// "The datetime value of a time element": its `datetime`, or its text,
    /// and in that case no element inside.
    fn time(&mut self, n: Node) {
        const RULE: &str = "opf.content_document.invalid_html5_datetime";
        const MUST: &str = "a date, a time, a duration or a time zone as HTML writes them, such as \"2026-01-31\", \"14:30\" or \"PT2H30M\"";
        if let Some(v) = n.attr_no_ns("datetime") {
            if !is_time_value(v) {
                self.bad_value(n, "datetime", MUST, RULE);
            }
        } else if n.children().any(|c| c.is_element()) {
            self.error(
                n,
                "a \"time\" element without a \"datetime\" attribute must contain text only",
                "htm.time.element_without_datetime",
                &[],
            );
        } else {
            let text: String = n.children().filter_map(|c| c.text()).collect();
            if !is_time_value(&text) {
                self.error(
                    n,
                    format!(
                        "a \"time\" element needs a \"datetime\" attribute, because its text \"{}\" is not {MUST}",
                        crate::xmlext::trim_xml_space(&text)
                    ),
                    "htm.time.text_without_datetime",
                    &[&text],
                );
            }
        }
    }

    fn area(&mut self, n: Node) {
        if !n.has_attr_no_ns("href") {
            for attr in ["target", "download", "ping", "referrerpolicy", "alt"] {
                if n.has_attr_no_ns(attr) {
                    self.not_allowed(n, attr, "an \"area\" without \"href\"");
                }
            }
        } else if !n.has_attr_no_ns("alt") {
            self.error(
                n,
                "an \"area\" with \"href\" must have an \"alt\" attribute",
                "htm.area.link_without_alt",
                &[],
            );
        }
        let shape = n.attr_no_ns("shape").unwrap_or("rect").to_ascii_lowercase();
        let coords = n.attr_no_ns("coords");
        let numbers: Option<Vec<f64>> = coords.and_then(|v| v.split(',').map(html_float).collect());
        // "Integers" in the prose, "a valid list of floating-point numbers" in
        // the definition: the wider of the two.
        let (ok, must) = match shape.as_str() {
            "default" => {
                if coords.is_some() {
                    self.not_allowed(n, "coords", "an \"area\" with shape=\"default\"");
                }
                return;
            }
            "circle" => (
                numbers.is_some_and(|v| v.len() == 3 && v[2] >= 0.0),
                "three numbers separated by commas: the center's x and y, and the radius",
            ),
            "poly" => (
                numbers.is_some_and(|v| v.len() >= 6 && v.len() % 2 == 0),
                "three or more pairs of numbers, all separated by commas",
            ),
            "rect" => (
                numbers.is_some_and(|v| v.len() == 4 && v[0] < v[2] && v[1] < v[3]),
                "four numbers separated by commas: left, top, right and bottom, with left below right and top below bottom",
            ),
            _ => return,
        };
        if ok {
            return;
        }
        if coords.is_some() {
            self.bad_value(n, "coords", must, "htm.area.coords");
        } else {
            self.error(
                n,
                format!("an \"area\" with shape=\"{shape}\" must have a \"coords\" attribute"),
                "htm.area.without_coords",
                &[&shape],
            );
        }
    }

    fn track(&mut self, n: Node) {
        if track_kind(n) == "subtitles" && !n.has_attr_no_ns("srclang") {
            self.error(
                n,
                "a subtitles \"track\" must have a \"srclang\" attribute; a \"track\" without \"kind\" is one",
                "htm.track.subtitles_without_srclang",
                &[],
            );
        }
    }

    /// The rules about the `track`s of one media element together.
    fn tracks(&mut self, media: Node) {
        let mut same = HashSet::new();
        let mut defaults = HashSet::new();
        for t in media.children().filter(|c| is_html(c, "track")) {
            let kind = track_kind(t);
            let lang = t.attr_no_ns("srclang").map(str::to_ascii_lowercase);
            if !same.insert((kind.clone(), lang, t.attr_no_ns("label"))) {
                self.error(
                    t,
                    "another \"track\" here has the same \"kind\", \"srclang\" and \"label\"",
                    "htm.track.duplicate",
                    &[],
                );
            }
            // Subtitles and captions share one default; metadata has no limit.
            let group = if kind == "captions" {
                "subtitles"
            } else {
                &kind
            };
            if t.has_attr_no_ns("default")
                && group != "metadata"
                && !defaults.insert(group.to_string())
            {
                self.attr_error(
                    t,
                    "default",
                    format!(
                        "only one \"{group}\" \"track\" here may have the \"default\" attribute"
                    ),
                    "htm.track.more_than_one_default",
                    &[group],
                );
            }
        }
    }

    /// HTML's table of "which other attributes may be specified on a given
    /// script element".
    fn script(&mut self, n: Node) {
        let external = n.has_attr_no_ns("src");
        let ty = n
            .attr_no_ns("type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (allowed, what): (&[&str], &str) = match ty.as_str() {
            "module" if external => (
                &[
                    "async",
                    "blocking",
                    "crossorigin",
                    "referrerpolicy",
                    "integrity",
                    "fetchpriority",
                ],
                "a module script",
            ),
            "module" => (
                &["async", "crossorigin", "referrerpolicy"],
                "a module script without \"src\"",
            ),
            "importmap" => (&[], "an import map"),
            "speculationrules" => (&[], "speculation rules"),
            t if t.is_empty() || is_script_media_type(t) => {
                if external {
                    self.unique_tokens(n, "blocking");
                    return;
                }
                (
                    &["nomodule", "crossorigin", "referrerpolicy"],
                    "a script without \"src\"",
                )
            }
            // With `src`, `xhtml.sch`'s `script-src-type` reports the type.
            _ if external => return,
            t => {
                if !is_mime_type(t) {
                    self.bad_value(
                        n,
                        "type",
                        "a media type, \"module\", \"importmap\" or \"speculationrules\"",
                        "htm.script.type",
                    );
                    return;
                }
                (&[], "a data block")
            }
        };
        for attr in [
            "nomodule",
            "async",
            "defer",
            "blocking",
            "crossorigin",
            "referrerpolicy",
            "integrity",
            "fetchpriority",
        ] {
            if n.has_attr_no_ns(attr) && !allowed.contains(&attr) {
                self.not_allowed(n, attr, what);
            }
        }
        self.unique_tokens(n, "blocking");
    }

    fn link(&mut self, n: Node) {
        let rel = n.attr_no_ns("rel").unwrap_or_default().to_ascii_lowercase();
        let has = |keywords: &[&str]| rel.xml_tokens().any(|t| keywords.contains(&t));
        // "If the rel attribute is used, the element is restricted to the head
        // element, unless every keyword is body-ok."
        if !n.has_attr_no_ns("itemprop")
            && !n.has_attr_no_ns("property")
            && !n
                .ancestors()
                .any(|a| is_html(&a, "head") || is_html(&a, "template"))
            && let Some(k) = rel.xml_tokens().find(|t| !BODY_OK.contains(t))
        {
            self.error(
                n,
                format!("a \"link\" with rel=\"{k}\" must be in the \"head\""),
                "htm.link.in_body",
                &[k],
            );
        }
        for (attr, keywords) in LINK_ATTRIBUTES {
            if n.has_attr_no_ns(attr) && !has(keywords) {
                let list: Vec<_> = keywords.iter().map(|k| format!("\"{k}\"")).collect();
                self.not_allowed(
                    n,
                    attr,
                    &format!(
                        "a \"link\" whose \"rel\" does not name {}",
                        list.join(" or ")
                    ),
                );
            }
        }
        if has(&["preload"]) {
            match n.attr_no_ns("as") {
                None => self.error(
                    n,
                    "a \"link\" whose \"rel\" names \"preload\" must have an \"as\" attribute",
                    "htm.link.preload_without_as",
                    &[],
                ),
                // A value that is no destination at all is the grammar's finding.
                Some(v) if !has(&["modulepreload"]) && is_module_destination(v) => self.bad_value(
                    n,
                    "as",
                    "\"fetch\", \"font\", \"image\", \"script\", \"style\" or \"track\" with rel=\"preload\"",
                    "htm.link.preload_as",
                ),
                _ => {}
            }
        }
        for attr in ["imagesrcset", "imagesizes"] {
            if n.has_attr_no_ns(attr)
                && !(has(&["preload"])
                    && n.attr_no_ns("as")
                        .is_some_and(|a| a.eq_ignore_ascii_case("image")))
            {
                self.not_allowed(n, attr, "a \"link\" that does not preload an image");
            }
        }
        self.image_set(n, "imagesrcset", "imagesizes", false, false);
        if has(&ICON) {
            self.unique_tokens(n, "sizes");
        }
        self.unique_tokens(n, "blocking");
    }

    /// "A keyword must not be specified more than once per rel attribute", and
    /// the synonyms "must not be used in documents" (4.6.8).
    fn rel(&mut self, n: Node) {
        self.unique_tokens(n, "rel");
        let value = n.attr_no_ns("rel").unwrap_or_default().to_ascii_lowercase();
        for (old, new) in [("copyright", "license"), ("previous", "prev")] {
            if value.xml_tokens().any(|t| t == old) {
                self.attr_error(
                    n,
                    "rel",
                    format!(
                        "attribute \"rel\" must not name \"{old}\"; HTML's keyword is \"{new}\""
                    ),
                    "htm.rel.synonym",
                    &[old, new],
                );
            }
        }
    }

    /// A `srcset` and its `sizes` (4.8.4.2). `auto` says whether `sizes` may be
    /// or begin with `auto`, `may_omit` whether widths do without `sizes`.
    fn image_set(&mut self, n: Node, set: &str, sizes: &str, auto: bool, may_omit: bool) {
        let found = n.attr_no_ns(set).map(srcset);
        if let Some(Err(why)) = &found {
            let value = n.attr_no_ns(set).unwrap_or_default();
            self.attr_error(
                n,
                set,
                format!("value of attribute \"{set}\" is invalid: {why}"),
                "htm.srcset.syntax",
                &[set, value],
            );
        }
        let found = found.and_then(Result::ok);
        let Some(size_list) = n.attr_no_ns(sizes) else {
            if !may_omit
                && let Some(Srcset {
                    has_widths: true, ..
                }) = found
            {
                self.attr_error(
                    n,
                    set,
                    format!(
                        "a \"{set}\" with widths such as \"400w\" needs a \"{sizes}\" attribute"
                    ),
                    "htm.srcset.widths_without_sizes",
                    &[set, sizes],
                );
            }
            return;
        };
        if !is_source_size_list(size_list) {
            self.bad_value(
                n,
                sizes,
                "lengths separated by commas, each but the last after a media condition, such as \"(max-width: 30em) 100vw, 50vw\"",
                "htm.sizes.syntax",
            );
        } else if sizes_begin_with_auto(size_list) && !auto {
            self.attr_error(
                n,
                sizes,
                format!("\"auto\" in \"{sizes}\" needs an \"img\" with loading=\"lazy\" whose \"sizes\" begins with \"auto\""),
                "htm.sizes.auto",
                &[sizes],
            );
        }
        if let Some(Srcset {
            has_others: true, ..
        }) = found
        {
            self.attr_error(
                n,
                set,
                format!(
                    "with \"{sizes}\", every image in \"{set}\" needs a width such as \"400w\""
                ),
                "htm.srcset.sizes_without_widths",
                &[set, sizes],
            );
        }
    }

    fn sandbox(&mut self, n: Node) {
        self.unique_tokens(n, "sandbox");
        let value = n
            .attr_no_ns("sandbox")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let has = |k: &str| value.xml_tokens().any(|t| t == k);
        for (extra, with) in [
            (
                "allow-top-navigation-by-user-activation",
                "allow-top-navigation",
            ),
            (
                "allow-top-navigation-to-custom-protocols",
                "allow-top-navigation",
            ),
            ("allow-top-navigation-to-custom-protocols", "allow-popups"),
        ] {
            if has(extra) && has(with) {
                self.attr_error(
                    n,
                    "sandbox",
                    format!(
                        "attribute \"sandbox\" must not name \"{extra}\" together with \"{with}\""
                    ),
                    "htm.iframe.redundant_sandbox",
                    &[extra, with],
                );
                return;
            }
        }
    }
}

/// "An img element allows auto-sizes if" (4.8.3). The letters must be first, with
/// no space or comment before or after them.
fn allows_auto_sizes(img: Node) -> bool {
    let lower = |a| img.attr_no_ns(a).unwrap_or_default().to_ascii_lowercase();
    let sizes = lower("sizes");
    lower("loading") == "lazy" && (sizes == "auto" || sizes.starts_with("auto,"))
}

/// "The nearest ancestor autofocus scoping root element" (6.6.7). What is in a
/// `template` is not in the document.
fn autofocus_scope<'a, 'i>(n: Node<'a, 'i>) -> Node<'a, 'i> {
    n.ancestors()
        .filter(|a| a.is_element())
        .find(|a| is_html(a, "dialog") || is_html(a, "template") || a.has_attr_no_ns("popover"))
        .unwrap_or_else(|| n.document().root_element())
}

/// A destination `modulepreload` takes and `preload` does not.
fn is_module_destination(v: &str) -> bool {
    !PRELOAD.iter().any(|p| v.eq_ignore_ascii_case(p))
        && [
            "audioworklet",
            "json",
            "paintworklet",
            "serviceworker",
            "sharedworker",
            "text",
            "worker",
        ]
        .iter()
        .any(|p| v.eq_ignore_ascii_case(p))
}

/// "The attribute's missing value default is the subtitles state, and its
/// invalid value default is the metadata state."
fn track_kind(n: Node) -> String {
    let kind = n
        .attr_no_ns("kind")
        .unwrap_or("subtitles")
        .to_ascii_lowercase();
    match kind.as_str() {
        "subtitles" | "captions" | "descriptions" | "chapters" => kind,
        _ => "metadata".to_string(),
    }
}

/// The syntaxes HTML lists for the datetime value of a `time` element.
fn is_time_value(v: &str) -> bool {
    month(v).is_some()
        || date(v).is_some()
        || is_yearless_date(v)
        || time(v).is_some()
        || date_time(v).is_some()
        || is_time_zone(v)
        || global_date_time(v).is_some()
        || week(v).is_some()
        || year(v).is_some()
        || is_duration(v)
}

/// February has 29 days here, "as if the year was a leap year".
fn is_yearless_date(v: &str) -> bool {
    date(&format!("2000-{}", v.strip_prefix("--").unwrap_or(v))).is_some()
}

/// `Z`, or a sign, two digits, an optional colon and two digits. A minus is for
/// an offset that is not zero.
fn is_time_zone(v: &str) -> bool {
    if v == "Z" {
        return true;
    }
    let Some(rest) = v.strip_prefix(['+', '-']) else {
        return false;
    };
    let (Some(h), Some(m)) = (rest.get(..2), rest.get(2..)) else {
        return false;
    };
    let h = digits(h, 2).filter(|h| *h < 24);
    let m = digits(m.strip_prefix(':').unwrap_or(m), 2).filter(|m| *m < 60);
    matches!((h, m), (Some(h), Some(m)) if v.starts_with('+') || h + m > 0)
}

fn global_date_time(v: &str) -> Option<()> {
    let clock = v.find(['T', ' '])? + 1;
    let zone = clock + v[clock..].find(['Z', '+', '-'])?;
    date_time(&v[..zone])?;
    is_time_zone(&v[zone..]).then_some(())
}

/// Digits, and for seconds a fraction of one to three digits.
fn is_amount(v: &str, seconds: bool) -> bool {
    let all = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match v.split_once('.') {
        Some((whole, f)) => seconds && all(whole) && all(f) && f.len() <= 3,
        None => all(v),
    }
}

/// `P`, then days, then `T` with hours, minutes and seconds; or amounts with a
/// unit each (`4h 18m 3s`), in any order and letter case, no unit twice.
fn is_duration(v: &str) -> bool {
    if let Some(rest) = v.strip_prefix('P') {
        let (days, clock) = match rest.split_once('T') {
            Some((d, t)) => (d, Some(t)),
            None => (rest, None),
        };
        let days_ok = days.strip_suffix('D').is_some_and(|d| is_amount(d, false));
        return match clock {
            None => days_ok,
            Some(mut t) => {
                if t.is_empty() || !(days.is_empty() || days_ok) {
                    return false;
                }
                for unit in ['H', 'M', 'S'] {
                    if let Some((amount, rest)) = t.split_once(unit) {
                        if !is_amount(amount, unit == 'S') {
                            return false;
                        }
                        t = rest;
                    }
                }
                t.is_empty()
            }
        };
    }
    let space = |c: char| c.is_ascii_whitespace();
    let mut rest = v.trim_matches(space);
    let mut seen = HashSet::new();
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        let unit = rest.as_bytes()[i].to_ascii_lowercase();
        if !b"wdhms".contains(&unit)
            || !is_amount(rest[..i].trim_matches(space), unit == b's')
            || !seen.insert(unit)
        {
            return false;
        }
        rest = &rest[i + 1..];
    }
    rest.is_empty() && !seen.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(body: &str) -> Vec<&'static str> {
        let text = format!("<div xmlns=\"http://www.w3.org/1999/xhtml\">{body}</div>");
        let doc = roxmltree::Document::parse(&text).unwrap();
        let mut r = Report::new();
        check(&doc, "c.xhtml", &mut r);
        r.messages.iter().filter_map(|m| m.rule).collect()
    }

    /// The first group is HTML's own examples; the second the rest of the
    /// grammar; the third epubcheck's `time-valid.xhtml`, where it differs.
    #[test]
    fn time_values() {
        for ok in [
            "2011-11",
            "2011-11-18",
            "11-18",
            "14:54",
            "14:54:39.929",
            "2011-11-18T14:54",
            "2011-11-18 14:54:39",
            "Z",
            "+0000",
            "+00:00",
            "-0800",
            "-08:00",
            "2011-11-18T14:54Z",
            "2011-11-18 06:54:39.929-08:00",
            "2011-W47",
            "2011",
            "0001",
            "PT4H18M3S",
            "4h 18m 3s",
            "--02-29",
            "12026",
            "P2D",
            "P2DT3M",
            "PT12.433S",
            "1w",
            "5 M",
            "  123123D  ",
            "123W 123H   32D 12S",
            "12.12S",
            "343H",
        ] {
            assert!(is_time_value(ok), "{ok}");
        }
        for bad in [
            "",
            "201",
            "0000",
            "01--31",
            "---12-31",
            "02-30",
            "2026-02-29",
            "2026-13",
            "24:00",
            "2019-01-25T 12:12:12Z",
            "2019-01-2512:12:12",
            "2019-01-25T12:12:12-0500Z",
            "2019-01-25 12:12:12-05 00",
            "2019-01-25 12:12:12.33777",
            "2018-W522",
            "2019W01",
            "08::40",
            "19:24:291",
            "-00:00",
            "+24:00",
            "P",
            "PT",
            "P32DT",
            "P1Y",
            "P32D223T12H",
            "PT2.1112S",
            "PT12H9",
            "P12T431M",
            "PT3M2H",
            "9123W12",
            "  1231 23D  ",
            "343HD",
            "1h 2h",
            "1.5h",
            "1y",
            "January",
            "2026-\u{661}\u{661}",
            "+é0",
        ] {
            assert!(!is_time_value(bad), "{bad:?}");
        }
    }

    #[test]
    fn what_depends_on_another_attribute() {
        for ok in [
            r#"<time>14:30</time><time datetime="2026">last <b>year</b></time>"#,
            r#"<ins datetime="2026-01-31"/><del datetime="2026-01-31T10:00Z"/>"#,
            r#"<area coords="0,0,5,5.5"/><area shape="DEFAULT" href="a" alt=""/>"#,
            r#"<area shape="circle" coords="-1,2,0"/><area shape="poly" coords="0,0,1,1,2,2"/>"#,
            r#"<video><track kind="captions"/><track srclang="en"/><track srclang="tr"/></video>"#,
            r#"<video><track kind="captions" default=""/><track kind="chapters" default=""/></video>"#,
            r#"<script/><script nomodule="" crossorigin=""/><script type="MODULE" async=""/>"#,
            r#"<script src="a" type="text/javascript" defer="" async="" blocking="render"/>"#,
            r#"<script type="application/json"/><script type="importmap"/>"#,
            r#"<link rel="Preload" as="font"/><link rel="modulepreload" as="worker"/>"#,
            r#"<head><link rel="alternate stylesheet" disabled="" integrity="a" blocking="render"/></head>"#,
            r#"<head><link rel="icon" href="a"/><meta name="theme-color" media="print" content="a"/></head>"#,
            r#"<link rel="Stylesheet" href="a"/><link itemprop="a" href="b"/>"#,
            r#"<meta property="a" content="b"/><template><meta content="a"/></template>"#,
            r#"<br aria-hidden="true"/><a href="b" itemprop="a"/>"#,
            r#"<link rel="preload" as="image" imagesrcset="a 1w" imagesizes="1px"/>"#,
            r#"<img alt="" srcset="a 1w, b 2w" sizes="50vw"/><img alt="" srcset="a, b 2x"/>"#,
            r#"<picture><source srcset="a 1w"/><img alt="" loading="lazy" sizes="auto" srcset="b 1w"/></picture>"#,
            r#"<p autofocus=""/><dialog><p autofocus=""/></dialog><p popover=""><b autofocus=""/></p>"#,
            r#"<button is="a-b"/><iframe allow="fullscreen"/><style media="print"/><a href="a" rel="next NOFOLLOW"/>"#,
            r#"<iframe sandbox="allow-scripts allow-popups"/><img controls="" alt="a"/>"#,
            r#"<details name="a" open=""/><details name="a"/><details open=""/><details open=""/>"#,
        ] {
            assert_eq!(rules(ok), Vec::<&str>::new(), "{ok}");
        }
        let not_for = "htm.attribute.not_for_element";
        for (bad, rule) in [
            (r#"<link rel="icon" href="a"/>"#, "htm.link.in_body"),
            (
                r#"<link rel="alternate stylesheet" href="a"/>"#,
                "htm.link.in_body",
            ),
            (r#"<meta content="a"/>"#, "htm.meta.in_body"),
            (
                r#"<head><meta name="author" media="print" content="a"/></head>"#,
                not_for,
            ),
            (r#"<br aria-label="a"/>"#, not_for),
            (r#"<a itemprop="a"/>"#, not_for),
            (r#"<img alt="" srcset="a 5q"/>"#, "htm.srcset.syntax"),
            (
                r#"<img alt="" srcset="a 1w"/>"#,
                "htm.srcset.widths_without_sizes",
            ),
            (
                r#"<img alt="" srcset="a 2x" sizes="1px"/>"#,
                "htm.srcset.sizes_without_widths",
            ),
            (
                r#"<img alt="" srcset="a 1w" sizes="b"/>"#,
                "htm.sizes.syntax",
            ),
            (
                r#"<img alt="" srcset="a 1w" sizes="auto"/>"#,
                "htm.sizes.auto",
            ),
            (
                r#"<picture><source srcset="a 1w"/><img alt=""/></picture>"#,
                "htm.srcset.widths_without_sizes",
            ),
            (
                r#"<p autofocus=""/><p autofocus=""/>"#,
                "htm.autofocus.more_than_one",
            ),
            (r#"<button is="a"/>"#, "htm.is.custom_element_name"),
            (r#"<iframe allow="a, b"/>"#, "htm.iframe.allow"),
            (r#"<style media="screen,"/>"#, "htm.media.query"),
            (
                r#"<a href="a" rel="next Next"/>"#,
                "htm.attribute.repeated_keyword",
            ),
            (r#"<a href="a" rel="copyright"/>"#, "htm.rel.synonym"),
            (
                r#"<time datetime="January"/>"#,
                "opf.content_document.invalid_html5_datetime",
            ),
            ("<time>January</time>", "htm.time.text_without_datetime"),
            (
                "<time><b>2026</b></time>",
                "htm.time.element_without_datetime",
            ),
            (r#"<ins datetime="2026-01-31T10:00"/>"#, "htm.edit.datetime"),
            (r#"<del datetime="2026-01"/>"#, "htm.edit.datetime"),
            (r#"<area shape="default" target="a"/>"#, not_for),
            (r#"<area shape="default" coords="1"/>"#, not_for),
            (
                r#"<area shape="default" href="a"/>"#,
                "htm.area.link_without_alt",
            ),
            (r#"<a target="b"/>"#, not_for),
            (r#"<area/>"#, "htm.area.without_coords"),
            (r#"<area coords="5,0,0,5"/>"#, "htm.area.coords"),
            (
                r#"<area shape="circle" coords="1, 2, 3"/>"#,
                "htm.area.coords",
            ),
            (
                r#"<area shape="poly" coords="0,0,1,1,2"/>"#,
                "htm.area.coords",
            ),
            (
                r#"<video><track/></video>"#,
                "htm.track.subtitles_without_srclang",
            ),
            (
                r#"<video><track srclang="en"/><track kind="SUBTITLES" srclang="EN"/></video>"#,
                "htm.track.duplicate",
            ),
            (
                r#"<video><track srclang="en" default=""/><track kind="captions" default=""/></video>"#,
                "htm.track.more_than_one_default",
            ),
            (r#"<script defer=""/>"#, not_for),
            (r#"<script src="a" type="module" defer=""/>"#, not_for),
            (r#"<script type="application/json" async=""/>"#, not_for),
            (r#"<script type="x"/>"#, "htm.script.type"),
            (
                r#"<script src="a" blocking="render render"/>"#,
                "htm.attribute.repeated_keyword",
            ),
            (r#"<link rel="stylesheet" as="style"/>"#, not_for),
            (r#"<head><link rel="icon" disabled=""/></head>"#, not_for),
            (
                r#"<link rel="preload" as="font" imagesrcset="a"/>"#,
                not_for,
            ),
            (r#"<link rel="preload"/>"#, "htm.link.preload_without_as"),
            (
                r#"<link rel="preload" as="worker"/>"#,
                "htm.link.preload_as",
            ),
            (
                r#"<iframe sandbox="allow-forms ALLOW-FORMS"/>"#,
                "htm.attribute.repeated_keyword",
            ),
            (
                r#"<iframe sandbox="allow-popups allow-top-navigation-to-custom-protocols"/>"#,
                "htm.iframe.redundant_sandbox",
            ),
            (r#"<img controls="" alt=""/>"#, not_for),
            (r#"<dialog tabindex="0"/>"#, not_for),
            (
                r#"<details name="a" open=""/><details name="a" open=""/>"#,
                "htm.details.more_than_one_open",
            ),
        ] {
            assert_eq!(rules(bad), [rule], "{bad}");
        }
    }
}
