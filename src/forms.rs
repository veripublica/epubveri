//! HTML's rules for form controls that a grammar cannot hold (EPUB 3 only):
//! what depends on an `input`'s `type`, and on two attributes together. The
//! values that stand alone are typed in `schemas/xhtml.rng`.
//!
//! Read from the HTML Standard, 4.10, on 2026-12-03. epubcheck 5.4.0 takes
//! validator.nu's grammar with most value types loosened, so it checks some of
//! this and not the rest; the difference is listed in `AGENTS.md`.
//!
//! Not checked: a `pattern` (a JavaScript regular expression), whether an autofill
//! field suits its control, and a radio button alone in its group.

use std::collections::HashSet;

use crate::htm::is_html;
use crate::ids::RSC_005;
use crate::report::{Report, Severity};
use crate::rng::datatype::html_float;
use crate::xmlext::{NodeExt, attr_no_ns_node};

pub(crate) type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

pub(crate) fn check(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    let mut form_names = HashSet::new();
    let mut c = Check { path, report };
    for n in doc.descendants().filter(|n| n.is_element()) {
        if !is_html(&n, n.tag_name().name()) {
            continue;
        }
        match n.tag_name().name() {
            "input" => c.input(n),
            "button" => c.button(n),
            "textarea" => c.textarea(n),
            "select" => {
                check_select(n, path, c.report);
                c.autocomplete(n, true, false);
            }
            "datalist" => check_datalist(n, path, c.report),
            "optgroup" => {
                if n.attr_no_ns("label").is_none() && !n.children().any(|l| is_html(&l, "legend")) {
                    c.error(
                        n,
                        "an \"optgroup\" without a \"legend\" must have a \"label\" attribute",
                        "htm.optgroup.without_label",
                        &[],
                    );
                }
            }
            "progress" => c.progress(n),
            "meter" => c.meter(n),
            "output" => c.output(n),
            "form" => {
                if let Some(name) = n.attr_no_ns("name")
                    && !name.is_empty()
                    && !form_names.insert(name)
                {
                    c.error(
                        n,
                        format!("more than one \"form\" in this document has the name \"{name}\""),
                        "htm.form.duplicate_name",
                        &[name],
                    );
                }
            }
            _ => {}
        }
    }
}

/// The attributes HTML ties to the `type` of an `input`. For each type, its
/// section lists the ones that "must not be specified and do not apply"; these
/// are the ones it leaves. `capture` is HTML Media Capture's, for file uploads.
const TYPED_ATTRIBUTES: [&str; 32] = [
    "accept",
    "alpha",
    "alt",
    "autocomplete",
    "capture",
    "checked",
    "colorspace",
    "dirname",
    "formaction",
    "formenctype",
    "formmethod",
    "formnovalidate",
    "formtarget",
    "height",
    "list",
    "max",
    "maxlength",
    "min",
    "minlength",
    "multiple",
    "pattern",
    "placeholder",
    "popovertarget",
    "popovertargetaction",
    "readonly",
    "required",
    "size",
    "src",
    "step",
    "switch",
    "value",
    "width",
];

/// What applies to an `input` of type `ty`, lower case; `None` for a type HTML
/// does not have, which is the grammar's finding.
fn attributes_for(ty: &str) -> Option<&'static [&'static str]> {
    Some(match ty {
        "hidden" => &["autocomplete", "dirname", "value"],
        "text" | "search" | "tel" | "url" => &[
            "autocomplete",
            "dirname",
            "list",
            "maxlength",
            "minlength",
            "pattern",
            "placeholder",
            "readonly",
            "required",
            "size",
            "value",
        ],
        "email" => &[
            "autocomplete",
            "dirname",
            "list",
            "maxlength",
            "minlength",
            "multiple",
            "pattern",
            "placeholder",
            "readonly",
            "required",
            "size",
            "value",
        ],
        "password" => &[
            "autocomplete",
            "dirname",
            "maxlength",
            "minlength",
            "pattern",
            "placeholder",
            "readonly",
            "required",
            "size",
            "value",
        ],
        "date" | "month" | "week" | "time" | "datetime-local" => &[
            "autocomplete",
            "list",
            "max",
            "min",
            "readonly",
            "required",
            "step",
            "value",
        ],
        "number" => &[
            "autocomplete",
            "list",
            "max",
            "min",
            "placeholder",
            "readonly",
            "required",
            "step",
            "value",
        ],
        "range" => &["autocomplete", "list", "max", "min", "step", "value"],
        "color" => &["alpha", "autocomplete", "colorspace", "list", "value"],
        "checkbox" => &["checked", "required", "switch", "value"],
        "radio" => &["checked", "required", "value"],
        "file" => &["accept", "capture", "multiple", "required"],
        "submit" => &[
            "dirname",
            "formaction",
            "formenctype",
            "formmethod",
            "formnovalidate",
            "formtarget",
            "popovertarget",
            "popovertargetaction",
            "value",
        ],
        "image" => &[
            "alt",
            "formaction",
            "formenctype",
            "formmethod",
            "formnovalidate",
            "formtarget",
            "height",
            "popovertarget",
            "popovertargetaction",
            "src",
            "width",
        ],
        "reset" | "button" => &["popovertarget", "popovertargetaction", "value"],
        _ => return None,
    })
}

pub(crate) struct Check<'r> {
    pub(crate) path: &'r str,
    pub(crate) report: &'r mut Report,
}

impl Check<'_> {
    pub(crate) fn error(
        &mut self,
        node: Node,
        text: impl Into<String>,
        rule: &'static str,
        params: &[&str],
    ) {
        self.report.push_node(
            RSC_005,
            Severity::Error,
            text,
            self.path,
            node,
            rule,
            params.iter().map(|p| p.to_string()).collect(),
        );
    }

    /// An attribute that must not be there, or whose value is wrong.
    pub(crate) fn attr_error(
        &mut self,
        node: Node,
        attr: &str,
        text: String,
        rule: &'static str,
        params: &[&str],
    ) {
        let Some(a) = attr_no_ns_node(node, attr) else {
            return;
        };
        self.report.push_node_attr(
            RSC_005,
            Severity::Error,
            text,
            self.path,
            node,
            a,
            rule,
            params.iter().map(|p| p.to_string()).collect(),
        );
    }

    pub(crate) fn bad_value(&mut self, node: Node, attr: &str, must: &str, rule: &'static str) {
        let value = node.attr_no_ns(attr).unwrap_or_default();
        self.attr_error(
            node,
            attr,
            format!(
                "value of attribute \"{attr}\" is invalid: \"{}\"; it must be {must}",
                value.replace('\n', "\\n").replace('\r', "\\r")
            ),
            rule,
            &[attr, value],
        );
    }

    fn input(&mut self, n: Node) {
        let ty = n.attr_no_ns("type").unwrap_or("text").to_ascii_lowercase();
        let Some(applies) = attributes_for(&ty) else {
            return;
        };
        for attr in TYPED_ATTRIBUTES {
            if n.attr_no_ns(attr).is_some() && !applies.contains(&attr) {
                self.attr_error(
                    n,
                    attr,
                    format!("attribute \"{attr}\" does not apply to an \"input\" of type \"{ty}\""),
                    "htm.input.attribute_not_for_type",
                    &[attr, &ty],
                );
            }
        }
        // "A label for the button must be provided in the value attribute,
        // though it may be the empty string."
        let needed: &[&str] = match ty.as_str() {
            "image" => &["src"],
            "button" => &["value"],
            _ => &[],
        };
        for attr in needed {
            if n.attr_no_ns(attr).is_none() {
                self.error(
                    n,
                    format!("an \"input\" of type \"{ty}\" must have the attribute \"{attr}\""),
                    "htm.input.missing_attribute",
                    &[attr, &ty],
                );
            }
        }
        if ty == "hidden"
            && n.attr_no_ns("value").is_some()
            && n.attr_no_ns("name")
                .is_some_and(|v| v.eq_ignore_ascii_case("_charset_"))
        {
            self.attr_error(
                n,
                "value",
                "a hidden \"input\" named \"_charset_\" must not have a \"value\"".to_string(),
                "htm.input.charset_with_value",
                &[],
            );
        }
        let rule = "htm.input.value_for_type";
        if let Some((must, ok)) = value_syntax(&ty, n.attr_no_ns("multiple").is_some()) {
            // Empty stands for no value, except where the type always has one.
            if n.attr_no_ns("value")
                .is_some_and(|v| !(v.is_empty() && ty != "range") && !ok(v))
            {
                self.bad_value(n, "value", must, rule);
            }
            if applies.contains(&"min") {
                let mut both = true;
                for attr in ["min", "max"] {
                    match n.attr_no_ns(attr) {
                        Some(v) if !ok(v) => {
                            both = false;
                            self.bad_value(n, attr, must, rule);
                        }
                        Some(_) => {}
                        None => both = false,
                    }
                }
                // A time of day wraps, so its range may span midnight.
                if both
                    && ty != "time"
                    && let (Some(min), Some(max)) = (n.attr_no_ns("min"), n.attr_no_ns("max"))
                    && is_above(&ty, min, max)
                {
                    self.attr_error(
                        n,
                        "max",
                        format!("\"max\" ({max}) must not be less than \"min\" ({min})"),
                        "htm.input.max_below_min",
                        &[min, max],
                    );
                }
            }
        }
        if applies.contains(&"placeholder")
            && n.attr_no_ns("placeholder").is_some_and(|v| !one_line(v))
        {
            self.bad_value(n, "placeholder", ONE_LINE, rule);
        }
        if ty == "file" && n.attr_no_ns("accept").is_some_and(|v| !is_accept(v)) {
            self.bad_value(
                n,
                "accept",
                "media types, \"audio/*\", \"video/*\", \"image/*\" or file extensions such as \".epub\", separated by commas, each once",
                rule,
            );
        }
        if applies.contains(&"maxlength") {
            self.lengths(n, n.attr_no_ns("value").unwrap_or_default());
        }
        if applies.contains(&"autocomplete") {
            self.autocomplete(n, ty != "hidden", true);
        }
    }

    /// `minlength`, `maxlength` and the length of the value, in UTF-16 units.
    fn lengths(&mut self, n: Node, value: &str) {
        let number = |attr| n.attr_no_ns(attr).and_then(html_non_negative_integer);
        let Some(max) = number("maxlength") else {
            return;
        };
        if let Some(min) = number("minlength")
            && min > max
        {
            self.attr_error(
                n,
                "minlength",
                format!("\"minlength\" ({min}) must not be more than \"maxlength\" ({max})"),
                "htm.form.minlength_above_maxlength",
                &[&min.to_string(), &max.to_string()],
            );
        }
        let length = value.encode_utf16().count() as u64;
        if length > max {
            self.attr_error(
                n,
                "maxlength",
                format!("the value has {length} characters, more than \"maxlength\" ({max})"),
                "htm.form.value_above_maxlength",
                &[&length.to_string(), &max.to_string()],
            );
        }
    }

    fn autocomplete(&mut self, n: Node, on_off: bool, webauthn: bool) {
        if n.attr_no_ns("autocomplete")
            .is_some_and(|v| !is_autocomplete(v, on_off, webauthn))
        {
            self.bad_value(
                n,
                "autocomplete",
                if on_off {
                    "\"on\", \"off\" or an autofill field name, such as \"email\""
                } else {
                    "an autofill field name, such as \"email\""
                },
                "htm.form.autocomplete_value",
            );
        }
    }

    fn button(&mut self, n: Node) {
        let ty = n.attr_no_ns("type").map(str::to_ascii_lowercase);
        let why = match ty.as_deref() {
            Some("reset") => "of type \"reset\"",
            Some("button") => "of type \"button\"",
            None if n.attr_no_ns("command").is_some() || n.attr_no_ns("commandfor").is_some() => {
                "with \"command\" or \"commandfor\" and no \"type\""
            }
            _ => return,
        };
        for attr in [
            "formaction",
            "formenctype",
            "formmethod",
            "formnovalidate",
            "formtarget",
        ] {
            self.attr_error(
                n,
                attr,
                format!("attribute \"{attr}\" does not apply to a \"button\" {why}"),
                "htm.button.attribute_not_for_type",
                &[attr],
            );
        }
    }

    fn textarea(&mut self, n: Node) {
        let text: String = n
            .children()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect();
        self.lengths(n, &text);
        self.autocomplete(n, true, true);
        if n.attr_no_ns("cols").is_none()
            && n.attr_no_ns("wrap")
                .is_some_and(|v| v.eq_ignore_ascii_case("hard"))
        {
            self.error(
                n,
                "a \"textarea\" with wrap=\"hard\" must have the attribute \"cols\"",
                "htm.textarea.hard_wrap_without_cols",
                &[],
            );
        }
    }

    fn progress(&mut self, n: Node) {
        let max = match n.attr_no_ns("max") {
            Some(v) => match html_float(v) {
                Some(max) if max > 0.0 => max,
                Some(_) => {
                    return self.bad_value(
                        n,
                        "max",
                        "a number above 0",
                        "htm.progress.out_of_range",
                    );
                }
                None => return,
            },
            None => 1.0,
        };
        if n.attr_no_ns("value")
            .and_then(html_float)
            .is_some_and(|v| !(0.0..=max).contains(&v))
        {
            self.bad_value(
                n,
                "value",
                &format!("from 0 to {max}"),
                "htm.progress.out_of_range",
            );
        }
    }

    fn meter(&mut self, n: Node) {
        if n.attr_no_ns("value").is_none() {
            self.error(
                n,
                "a \"meter\" must have the attribute \"value\"",
                "htm.meter.without_value",
                &[],
            );
        }
        // An attribute that is no number is the grammar's finding, and no
        // bound can be read from it.
        let number = |attr, default| n.attr_no_ns(attr).map_or(Some(default), html_float);
        let (Some(min), Some(max)) = (number("min", 0.0), number("max", 1.0)) else {
            return;
        };
        if min > max {
            let text = format!(
                "the minimum of a \"meter\" ({min}) must not be more than its maximum ({max})"
            );
            return self.error(n, text, "htm.meter.out_of_range", &[]);
        }
        for attr in ["value", "low", "high", "optimum"] {
            if n.attr_no_ns(attr)
                .and_then(html_float)
                .is_some_and(|v| !(min..=max).contains(&v))
            {
                self.bad_value(
                    n,
                    attr,
                    &format!("from {min} to {max}"),
                    "htm.meter.out_of_range",
                );
            }
        }
        let given = |attr| n.attr_no_ns(attr).and_then(html_float);
        if let (Some(low), Some(high)) = (given("low"), given("high"))
            && low > high
        {
            self.attr_error(
                n,
                "low",
                format!("\"low\" ({low}) must not be more than \"high\" ({high})"),
                "htm.meter.out_of_range",
                &["low", n.attr_no_ns("low").unwrap_or_default()],
            );
        }
    }

    fn output(&mut self, n: Node) {
        let mut seen = HashSet::new();
        let twice = n
            .attr_no_ns("for")
            .and_then(|v| v.split_ascii_whitespace().find(|t| !seen.insert(*t)));
        if let Some(id) = twice {
            self.attr_error(
                n,
                "for",
                format!("the \"for\" attribute names \"{id}\" more than once"),
                "htm.output.duplicate_for",
                &[id],
            );
        }
    }
}

const ONE_LINE: &str = "text without a line break";

fn one_line(v: &str) -> bool {
    !v.contains(['\n', '\r'])
}

type Syntax = (&'static str, fn(&str) -> bool);

/// What a `value` (and `min` and `max`, where they apply) must be.
fn value_syntax(ty: &str, multiple: bool) -> Option<Syntax> {
    Some(match ty {
        "text" | "search" | "tel" | "password" => (ONE_LINE, one_line),
        "url" => ("an absolute URL", |v| {
            crate::url::is_absolute(v)
                && !crate::url::has_syntax_error(v)
                && crate::url::unit_error(v).is_none()
        }),
        "email" if multiple => ("e-mail addresses separated by commas", |v| {
            v.split(',')
                .all(|a| is_email(a.trim_matches(|c: char| c.is_ascii_whitespace())))
        }),
        "email" => ("one e-mail address", is_email),
        "date" => ("a date, such as \"2026-01-31\"", |v| date(v).is_some()),
        "month" => ("a year and month, such as \"2026-01\"", |v| {
            month(v).is_some()
        }),
        "week" => ("a year and week, such as \"2026-W05\"", |v| {
            week(v).is_some()
        }),
        "time" => ("a time, such as \"14:30\"", |v| time(v).is_some()),
        "datetime-local" => (
            "a date and time without a time zone, such as \"2026-01-31T14:30\"",
            |v| date_time(v).is_some(),
        ),
        "color" => ("a CSS color, such as \"#1a2b3c\"", |v| {
            v.is_empty() || crate::attr_values::is_css_color(v)
        }),
        "number" | "range" => ("a number", |v| html_float(v).is_some()),
        _ => return None,
    })
}

/// Whether `a` is more than `b`, both valid for the type.
fn is_above(ty: &str, a: &str, b: &str) -> bool {
    let key = |v| match ty {
        "date" => date(v),
        "month" => month(v),
        "week" => week(v),
        _ => date_time(v),
    };
    match ty {
        "number" | "range" => html_float(a) > html_float(b),
        _ => key(a) > key(b),
    }
}

/// A moment as fields that compare in order: year, month or week, day,
/// milliseconds.
type Moment = [u64; 4];

/// `n` ASCII digits.
pub(crate) fn digits(s: &str, n: usize) -> Option<u64> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok())?
}

/// "Four or more ASCII digits, representing year, where year > 0".
pub(crate) fn year(s: &str) -> Option<u64> {
    (s.len() >= 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| html_non_negative_integer(s))?
        .filter(|y| *y > 0)
}

pub(crate) fn month(s: &str) -> Option<Moment> {
    let (y, m) = s.split_once('-')?;
    Some([
        year(y)?,
        digits(m, 2).filter(|m| (1..=12).contains(m))?,
        0,
        0,
    ])
}

pub(crate) fn date(s: &str) -> Option<Moment> {
    let (ym, d) = s.rsplit_once('-')?;
    let [y, m, ..] = month(ym)?;
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    Some([y, m, digits(d, 2).filter(|d| (1..=last).contains(d))?, 0])
}

/// The last week of a year is 53 when the year begins on a Thursday, or on a
/// Wednesday and is a leap year; 52 otherwise.
pub(crate) fn week(s: &str) -> Option<Moment> {
    let (y, w) = s.split_once("-W")?;
    let y = year(y)?;
    // The weekday on which 31 December falls, Sunday being 0. A year has 53
    // weeks when its last day is a Thursday, or the year before ended on a
    // Wednesday. The calendar repeats every 400 years.
    let last_day = |y: u64| (y + y / 4 - y / 100 + y / 400) % 7;
    let cycle = y % 400 + 400;
    let weeks = if last_day(cycle) == 4 || last_day(cycle - 1) == 3 {
        53
    } else {
        52
    };
    Some([y, digits(w, 2).filter(|w| (1..=weeks).contains(w))?, 0, 0])
}

pub(crate) fn time(s: &str) -> Option<u64> {
    let (h, rest) = s.split_once(':')?;
    let (m, sec) = match rest.split_once(':') {
        Some((m, sec)) => (m, Some(sec)),
        None => (rest, None),
    };
    let h = digits(h, 2).filter(|h| *h < 24)?;
    let m = digits(m, 2).filter(|m| *m < 60)?;
    let ms = match sec {
        None => 0,
        Some(sec) => {
            let (whole, fraction) = match sec.split_once('.') {
                Some((w, f)) => (w, Some(f)),
                None => (sec, None),
            };
            let whole = digits(whole, 2).filter(|s| *s < 60)?;
            let fraction = match fraction {
                None => 0,
                Some(f) if (1..=3).contains(&f.len()) => {
                    digits(f, f.len())? * 10u64.pow(3 - f.len() as u32)
                }
                Some(_) => return None,
            };
            whole * 1000 + fraction
        }
    };
    Some((h * 60 + m) * 60_000 + ms)
}

pub(crate) fn date_time(s: &str) -> Option<Moment> {
    let (d, t) = s.split_once(['T', ' '])?;
    let [y, m, d, _] = date(d)?;
    Some([y, m, d, time(t)?])
}

/// `1*( atext / "." ) "@" label *( "." label )`, a label being letters, digits
/// and inner hyphens, 63 at most.
fn is_email(v: &str) -> bool {
    let Some((local, domain)) = v.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b))
        && domain.split('.').all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
}

/// "A set of comma-separated tokens", each trimmed, none twice in any case.
fn is_accept(v: &str) -> bool {
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    };
    let mut seen = HashSet::new();
    v.split(',').all(|t| {
        let t = t
            .trim_matches(|c: char| c.is_ascii_whitespace())
            .to_ascii_lowercase();
        // `audio/*`, `video/*` and `image/*` are media types by this test too,
        // `*` being a token character; `text/*` is, and HTML does not name it.
        let ok = t.starts_with('.')
            || t.split_once('/').is_some_and(|(ty, sub)| {
                token(ty) && token(sub) && (sub != "*" || ["audio", "video", "image"].contains(&ty))
            });
        ok && seen.insert(t)
    })
}

const AUTOFILL_FIELDS: [&str; 44] = [
    "name",
    "honorific-prefix",
    "given-name",
    "additional-name",
    "family-name",
    "honorific-suffix",
    "nickname",
    "username",
    "new-password",
    "current-password",
    "one-time-code",
    "organization-title",
    "organization",
    "street-address",
    "address-line1",
    "address-line2",
    "address-line3",
    "address-level4",
    "address-level3",
    "address-level2",
    "address-level1",
    "country",
    "country-name",
    "postal-code",
    "cc-name",
    "cc-given-name",
    "cc-additional-name",
    "cc-family-name",
    "cc-number",
    "cc-exp",
    "cc-exp-month",
    "cc-exp-year",
    "cc-csc",
    "cc-type",
    "transaction-currency",
    "transaction-amount",
    "language",
    "bday",
    "bday-day",
    "bday-month",
    "bday-year",
    "sex",
    "url",
    "photo",
];

const AUTOFILL_CONTACT_FIELDS: [&str; 10] = [
    "tel",
    "tel-country-code",
    "tel-national",
    "tel-area-code",
    "tel-local",
    "tel-local-prefix",
    "tel-local-suffix",
    "tel-extension",
    "email",
    "impp",
];

/// `on`, `off`, or HTML's "autofill detail tokens" in their order.
fn is_autocomplete(v: &str, on_off: bool, webauthn: bool) -> bool {
    let v = v.to_ascii_lowercase();
    let mut tokens = v.split_ascii_whitespace().peekable();
    if on_off
        && matches!(
            v.trim_matches(|c: char| c.is_ascii_whitespace()),
            "on" | "off"
        )
    {
        return true;
    }
    tokens.next_if(|t| t.starts_with("section-"));
    tokens.next_if(|t| matches!(*t, "shipping" | "billing"));
    let contact = tokens
        .next_if(|t| matches!(*t, "home" | "work" | "mobile" | "fax" | "pager"))
        .is_some();
    let field = tokens.next().is_some_and(|t| {
        AUTOFILL_CONTACT_FIELDS.contains(&t) || (!contact && AUTOFILL_FIELDS.contains(&t))
    });
    if webauthn {
        tokens.next_if(|t| *t == "webauthn");
    }
    field && tokens.next().is_none()
}

/// HTML's "rules for parsing non-negative integers": leading white space and a
/// sign are skipped, and what follows the digits is ignored. A number too long
/// for `u64` is only ever compared with 1, so it saturates.
fn html_non_negative_integer(s: &str) -> Option<u64> {
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return None;
    }
    let n = digits.bytes().fold(0u64, |n, b| {
        n.saturating_mul(10).saturating_add(u64::from(b - b'0'))
    });
    (!negative || n == 0).then_some(n)
}

/// The first `option` of a `select`'s "list of options", with whether an
/// `optgroup` stands between the two. Only elements that can hold no option of
/// this `select` are stepped over, as HTML's algorithm does.
fn first_option<'a, 'i>(
    parent: roxmltree::Node<'a, 'i>,
    in_group: bool,
) -> Option<(roxmltree::Node<'a, 'i>, bool)> {
    for n in parent.children().filter(|n| n.is_element()) {
        if is_html(&n, "option") {
            return Some((n, in_group));
        }
        let group = is_html(&n, "optgroup");
        if (group && in_group)
            || ["select", "hr", "datalist", "selectedcontent"]
                .iter()
                .any(|name| is_html(&n, name))
        {
            continue;
        }
        if let Some(found) = first_option(n, in_group || group) {
            return Some(found);
        }
    }
    None
}

/// EPUB 3, two rules of HTML's `select` that turn on its display size (the
/// `size` value as HTML reads it, else 4 with `multiple` and 1 without):
///
/// - "Zero or one button elements if the select is a drop-down box". Above 1
///   it is a list box. `multiple` with a size of 1 may be either, so that is
///   not reported.
/// - "If a select element has a required attribute specified, does not have a
///   multiple attribute specified, and has a display size of 1, then the
///   select element must have a placeholder label option": the first option,
///   outside any `optgroup`, with an empty value.
///
/// epubcheck 5.4.0 checks neither.
fn check_select(select: Node, path: &str, report: &mut Report) {
    let multiple = select.attr_no_ns("multiple").is_some();
    let display_size = select
        .attr_no_ns("size")
        .and_then(html_non_negative_integer)
        .unwrap_or(if multiple { 4 } else { 1 });
    if display_size > 1 {
        for button in select.children().filter(|n| is_html(n, "button")) {
            report.push_node(
                RSC_005,
                Severity::Error,
                format!(
                    "a \"select\" that shows more than one row (here {display_size}) must not contain a \"button\""
                ),
                path.to_string(),
                button,
                "opf.content_document.select_button_drop_down_only",
                Vec::new(),
            );
        }
    }
    if display_size == 1 && !multiple && select.attr_no_ns("required").is_some() {
        let placeholder = first_option(select, false).is_some_and(|(option, in_group)| {
            !in_group
                && match option.attr_no_ns("value") {
                    Some(v) => v.is_empty(),
                    None => option
                        .descendants()
                        .filter(|n| n.is_text() && !n.ancestors().any(|a| is_html(&a, "script")))
                        .all(|n| n.text().is_none_or(crate::xmlext::is_xml_blank)),
                }
        });
        if !placeholder {
            report.push_node(
                RSC_005,
                Severity::Error,
                "a \"select\" with \"required\" must begin with an \"option\" whose value is empty, outside any \"optgroup\"",
                path.to_string(),
                select,
                "htm.select.required_without_placeholder",
                Vec::new(),
            );
        }
    }
}

/// EPUB 3: HTML's `datalist` holds "either: phrasing content" or "zero or more
/// option and script-supporting elements", and the grammar, like epubcheck's,
/// takes the two mixed. Reported once, at the first child that does not belong
/// beside an `option`.
fn check_datalist(list: Node, path: &str, report: &mut Report) {
    if !list.children().any(|n| is_html(&n, "option")) {
        return;
    }
    let stray = list.children().find(|n| {
        if n.is_element() {
            !["option", "script", "template"]
                .iter()
                .any(|name| is_html(n, name))
        } else {
            n.is_text() && !n.text().is_none_or(crate::xmlext::is_xml_blank)
        }
    });
    let Some(stray) = stray else { return };
    let what = if stray.is_element() {
        format!("\"{}\"", stray.tag_name().name())
    } else {
        "text".to_string()
    };
    report.push_node(
        RSC_005,
        Severity::Error,
        format!("a \"datalist\" with \"option\" children must not also contain {what}"),
        path.to_string(),
        if stray.is_element() { stray } else { list },
        "htm.datalist.mixed_content",
        Vec::new(),
    );
}

#[cfg(test)]
mod tests {
    use crate::report::Report;

    #[test]
    fn a_select_follows_its_display_size_and_a_datalist_is_not_mixed() {
        let rules = |body: &str| {
            let text = format!("<p xmlns=\"http://www.w3.org/1999/xhtml\">{body}</p>");
            let doc = roxmltree::Document::parse(&text).unwrap();
            let mut r = Report::new();
            super::check(&doc, "c.xhtml", &mut r);
            r.messages.iter().filter_map(|m| m.rule).collect::<Vec<_>>()
        };
        let o = "<option value=\"\">a</option><option>b</option>";
        for ok in [
            format!("<select><button>x</button>{o}</select>"),
            format!("<select size=\"1\"><button>x</button>{o}</select>"),
            // The parser reads 1.5 as 1; the value itself is the grammar's.
            format!("<select size=\"1.5\"><button>x</button>{o}</select>"),
            // May be a drop-down box or a list box.
            format!("<select multiple=\"\" size=\"1\"><button>x</button>{o}</select>"),
            format!("<select required=\"\">{o}</select>"),
            format!("<select required=\"\"><div>{o}</div></select>"),
            "<select required=\"\"><option> </option></select>".into(),
            "<select required=\"\" size=\"2\"><option>b</option></select>".into(),
            "<select required=\"\" multiple=\"\"><option>b</option></select>".into(),
            "<select required=\"\"><button><datalist><option>z</option></datalist></button><option value=\"\">a</option></select>".into(),
            "<datalist> <option>b</option><!-- c --><script></script></datalist>".into(),
            "<datalist><label>l <select><option>b</option></select></label></datalist>".into(),
        ] {
            assert_eq!(rules(&ok), Vec::<&str>::new(), "{ok}");
        }
        let button = "opf.content_document.select_button_drop_down_only";
        let required = "htm.select.required_without_placeholder";
        let mixed = "htm.datalist.mixed_content";
        for (bad, rule) in [
            (
                format!("<select size=\"2\"><button>x</button>{o}</select>"),
                button,
            ),
            (
                format!("<select multiple=\"\"><button>x</button>{o}</select>"),
                button,
            ),
            (
                "<select required=\"\"><option>b</option></select>".into(),
                required,
            ),
            ("<select required=\"\"></select>".into(), required),
            (
                format!("<select required=\"\"><optgroup label=\"g\">{o}</optgroup></select>"),
                required,
            ),
            ("<datalist>text<option>b</option></datalist>".into(), mixed),
            (
                "<datalist><label>l</label><option>b</option><i>c</i></datalist>".into(),
                mixed,
            ),
        ] {
            assert_eq!(rules(&bad), vec![rule], "{bad}");
        }
    }

    /// The rules, without repeats, that `body` breaks in forms.rs.
    fn rules(body: &str) -> Vec<&'static str> {
        let text = format!("<p xmlns=\"http://www.w3.org/1999/xhtml\">{body}</p>");
        let doc = roxmltree::Document::parse(&text).unwrap();
        let mut r = Report::new();
        super::check(&doc, "c.xhtml", &mut r);
        r.messages.iter().filter_map(|m| m.rule).collect()
    }

    #[test]
    fn an_input_is_held_to_its_type() {
        for ok in [
            r#"<input type="TEXT" size="3" value="a"/>"#,
            r#"<input type="hidden" name="_charset_"/>"#,
            r#"<input type="button" value=""/>"#,
            r#"<input type="checkbox" checked="" switch="" required=""/>"#,
            r#"<input type="color" value="rebeccapurple" alpha=""/>"#,
            r#"<input type="number" min="-1.5" max="1e3" value="" placeholder="n"/>"#,
            r#"<input type="time" min="22:00" max="02:00:30.5"/>"#,
            r#"<input type="week" value="2026-W53"/>"#,
            r#"<input type="date" value="2000-02-29" min="999999-12-31"/>"#,
            r#"<input type="datetime-local" value="2026-01-01 10:00"/>"#,
            r#"<input type="email" multiple="" value="a@b.c, d.e@f-g"/>"#,
            r#"<input type="url" value=" https://example.com/ "/>"#,
            r#"<input type="file" accept=".epub, image/*,application/epub+zip" capture="user"/>"#,
            // The emoji is two UTF-16 units.
            r#"<input maxlength="2" minlength="2" value="😀"/>"#,
            // A type HTML does not have is the grammar's finding alone.
            r#"<input type="foo" checked="" src="a"/>"#,
        ] {
            assert_eq!(rules(ok), Vec::<&str>::new(), "{ok}");
        }
        let (attr, value) = (
            "htm.input.attribute_not_for_type",
            "htm.input.value_for_type",
        );
        for (bad, rule) in [
            (r#"<input checked=""/>"#, attr),
            (r#"<input type="CHECKBOX" size="1"/>"#, attr),
            (r#"<input type="file" value=""/>"#, attr),
            (r#"<input type="text" capture="user"/>"#, attr),
            (r#"<input type="button"/>"#, "htm.input.missing_attribute"),
            (
                r#"<input type="image" alt="a"/>"#,
                "htm.input.missing_attribute",
            ),
            (
                r#"<input type="hidden" name="_CHARSET_" value=""/>"#,
                "htm.input.charset_with_value",
            ),
            (r#"<input value="a&#10;b"/>"#, value),
            (r#"<input placeholder="a&#13;b"/>"#, value),
            (r#"<input type="range" value=""/>"#, value),
            (r#"<input type="number" max="x"/>"#, value),
            (r#"<input type="date" value="2100-02-29"/>"#, value),
            (r#"<input type="month" value="2026-13"/>"#, value),
            (r#"<input type="week" value="2025-W53"/>"#, value),
            (r#"<input type="time" value="24:00"/>"#, value),
            (
                r#"<input type="datetime-local" value="2026-01-01T10:00Z"/>"#,
                value,
            ),
            (r#"<input type="email" value="a@b.c,d@e"/>"#, value),
            (r#"<input type="email" value="a@-b"/>"#, value),
            (r#"<input type="url" value="a/b"/>"#, value),
            (r#"<input type="file" accept="epub"/>"#, value),
            (r#"<input type="file" accept="text/*"/>"#, value),
            (r#"<input type="file" accept=".a,.A"/>"#, value),
            (
                r#"<input type="number" min="10" max="9"/>"#,
                "htm.input.max_below_min",
            ),
            (
                r#"<input type="date" min="10000-01-01" max="9999-01-01"/>"#,
                "htm.input.max_below_min",
            ),
            (
                r#"<input minlength="2" maxlength="1"/>"#,
                "htm.form.minlength_above_maxlength",
            ),
            (
                r#"<input maxlength="1" value="ab"/>"#,
                "htm.form.value_above_maxlength",
            ),
        ] {
            assert_eq!(rules(bad), [rule], "{bad}");
        }
    }

    /// ISO 8601's long years between 2000 and 2030, against the rule used.
    #[test]
    fn a_year_has_53_weeks_when_iso_says_so() {
        let long: Vec<u64> = (2000..2030)
            .filter(|y| super::week(&format!("{y}-W53")).is_some())
            .collect();
        assert_eq!(long, [2004, 2009, 2015, 2020, 2026]);
    }

    #[test]
    fn autocomplete_is_on_off_or_autofill_tokens_in_order() {
        for ok in [
            "on",
            "OFF",
            "email",
            "section-a shipping home tel",
            "billing cc-name",
            "username webauthn",
        ] {
            assert!(super::is_autocomplete(ok, true, true), "{ok}");
        }
        for bad in [
            "",
            "false",
            "on email",
            "tel home",
            "home name",
            "name shipping",
            "webauthn",
            "tel tel",
        ] {
            assert!(!super::is_autocomplete(bad, true, true), "{bad:?}");
        }
        assert!(
            !super::is_autocomplete("off", false, true),
            "a hidden input"
        );
        assert!(
            !super::is_autocomplete("username webauthn", true, false),
            "a select"
        );
    }

    #[test]
    fn the_other_controls() {
        for ok in [
            r#"<button formaction="a">x</button>"#,
            r#"<textarea wrap="hard" cols="9" maxlength="3">abc</textarea>"#,
            r#"<progress value="3" max="4"/>"#,
            r#"<meter value="0" min="-1" low="0" high="0"/>"#,
            r#"<select><optgroup><legend>l</legend></optgroup></select>"#,
            r#"<form name="a"/><form name="b"/><form/><form/>"#,
            r#"<output for="a b"/>"#,
        ] {
            assert_eq!(rules(ok), Vec::<&str>::new(), "{ok}");
        }
        for (bad, rule) in [
            (
                r#"<button type="reset" formaction="a">x</button>"#,
                "htm.button.attribute_not_for_type",
            ),
            (
                r#"<button command="--x" formmethod="get">x</button>"#,
                "htm.button.attribute_not_for_type",
            ),
            (
                r#"<textarea wrap="HARD"/>"#,
                "htm.textarea.hard_wrap_without_cols",
            ),
            (
                r#"<textarea maxlength="2">abc</textarea>"#,
                "htm.form.value_above_maxlength",
            ),
            (
                r#"<textarea autocomplete="no"/>"#,
                "htm.form.autocomplete_value",
            ),
            (r#"<progress value="2"/>"#, "htm.progress.out_of_range"),
            (r#"<progress max="0"/>"#, "htm.progress.out_of_range"),
            (r#"<meter/>"#, "htm.meter.without_value"),
            (r#"<meter value="2"/>"#, "htm.meter.out_of_range"),
            (r#"<meter value="0" min="5"/>"#, "htm.meter.out_of_range"),
            (
                r#"<meter value="0" low="1" high="0"/>"#,
                "htm.meter.out_of_range",
            ),
            (
                r#"<select><optgroup/></select>"#,
                "htm.optgroup.without_label",
            ),
            (
                r#"<form name="a"/><form name="a"/>"#,
                "htm.form.duplicate_name",
            ),
            (r#"<output for="a a"/>"#, "htm.output.duplicate_for"),
        ] {
            assert_eq!(rules(bad), [rule], "{bad}");
        }
    }
}
