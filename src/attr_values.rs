//! HTML attribute values with a small language of their own: `srcset`, `sizes`,
//! `media`, `allow`, a CSS color, and the name in `is`. `attrs.rs` and
//! `forms.rs` say where each one applies. The CSS is read by styloria.

use std::collections::HashSet;

use styloria::{
    BlockItem, BlockKind, ComponentValue, MediaQuery, Spanned, Token, ValueCheck, check_value,
    parse_block_contents, parse_media_query_list,
};

use crate::rng::datatype::html_float;

type Values<'a> = Vec<Spanned<ComponentValue<'a>>>;

/// The CSS component values of an attribute. `css` is the value in parentheses, as
/// a declaration: a `;`, a `}` or a `!important` stays in it, for the grammar to
/// refuse. `None` when a `)` of its own closes them.
fn css_values(css: &str) -> Option<Values<'_>> {
    let (mut items, _) = parse_block_contents(css);
    let (Some(BlockItem::Declaration(d)), true) = (items.pop(), items.is_empty()) else {
        return None;
    };
    let mut value = d.node.value;
    match (value.pop()?.node, value.is_empty()) {
        (ComponentValue::Block(b), true) if b.kind == BlockKind::Paren => Some(b.values),
        _ => None,
    }
}

fn in_parentheses(v: &str) -> String {
    format!("x:({v})")
}

fn is_space(v: &Spanned<ComponentValue>) -> bool {
    matches!(v.node, ComponentValue::Token(Token::Whitespace))
}

fn split_commas<'v, 'a>(
    values: &'v [Spanned<ComponentValue<'a>>],
) -> impl Iterator<Item = Vec<&'v ComponentValue<'a>>> {
    values
        .split(|v| matches!(v.node, ComponentValue::Token(Token::Comma)))
        .map(|part| {
            part.iter()
                .filter(|v| !is_space(v))
                .map(|v| &v.node)
                .collect()
        })
}

fn is_word(v: &ComponentValue, word: &str) -> bool {
    matches!(v, ComponentValue::Token(Token::Ident(w)) if w.eq_ignore_ascii_case(word))
}

/// A `<media-condition>`: parenthesised parts, after one `not`, or joined by
/// `and` alone or `or` alone. What is inside the parentheses is not read, as
/// `<general-enclosed>` takes anything there.
fn is_media_condition(values: &[&ComponentValue], or_allowed: bool) -> bool {
    let enclosed = |v: &ComponentValue| match v {
        ComponentValue::Block(b) => b.kind == BlockKind::Paren,
        ComponentValue::Function { .. } => true,
        _ => false,
    };
    match values {
        [not, part] if is_word(not, "not") => enclosed(part),
        [first, rest @ ..] if enclosed(first) => {
            let joined_by = |word| {
                rest.chunks(2)
                    .all(|c| matches!(c, [w, part] if is_word(w, word) && enclosed(part)))
            };
            joined_by("and") || (or_allowed && joined_by("or"))
        }
        _ => false,
    }
}

/// HTML 2.3.10: the `<media-query-list>` of Media Queries 4. An empty list is one.
pub(crate) fn is_media_query_list(v: &str) -> bool {
    let css = in_parentheses(v);
    if v.trim().is_empty() {
        return true;
    }
    let Some(values) = css_values(&css) else {
        return false;
    };
    parse_media_query_list(&values)
        .queries
        .iter()
        .all(|q| match &q.node {
            MediaQuery::Invalid => false,
            MediaQuery::Query {
                media_type,
                condition,
                ..
            } => condition.as_ref().is_none_or(|c| {
                let c: Vec<_> = c.iter().filter(|v| !is_space(v)).map(|v| &v.node).collect();
                is_media_condition(&c, media_type.is_none())
            }),
        })
}

/// HTML 4.10.5.1.14: "a CSS color". What styloria cannot settle passes.
pub(crate) fn is_css_color(v: &str) -> bool {
    const FOR_ANY_PROPERTY: [&str; 6] = [
        "inherit",
        "initial",
        "unset",
        "revert",
        "revert-layer",
        "revert-rule",
    ];
    css_values(&in_parentheses(v)).is_some_and(|values| {
        !values.is_empty()
            && !FOR_ANY_PROPERTY
                .iter()
                .any(|w| values.iter().any(|v| is_word(&v.node, w)))
            && check_value("color", &values) != ValueCheck::Invalid
    })
}

/// Whether a `sizes` is, or begins with, `auto`.
pub(crate) fn sizes_begin_with_auto(v: &str) -> bool {
    css_values(&in_parentheses(v)).is_some_and(|values| {
        split_commas(&values)
            .next()
            .is_some_and(|p| matches!(p[..], [w] if is_word(w, "auto")))
    })
}

/// HTML 4.8.4.2.2: `auto`, or sizes with a media condition each and a last one
/// without, which an `auto` may precede.
pub(crate) fn is_source_size_list(v: &str) -> bool {
    let css = in_parentheses(v);
    let Some(values) = css_values(&css) else {
        return false;
    };
    let mut parts: Vec<_> = split_commas(&values).collect();
    if matches!(parts[0][..], [w] if is_word(w, "auto")) {
        if parts.len() == 1 {
            return true;
        }
        parts.remove(0);
    }
    let Some((last, sizes)) = parts.split_last() else {
        return false;
    };
    matches!(last[..], [size] if is_source_size(size))
        && sizes.iter().all(|s| {
            s.split_last()
                .is_some_and(|(size, c)| is_source_size(size) && is_media_condition(c, true))
        })
}

/// A `<length>` that is not negative. `outline-offset` takes a length and nothing
/// else, so styloria can answer for the units. What a math function gives is not
/// worked out.
fn is_source_size(v: &ComponentValue) -> bool {
    const OTHER_FUNCTIONS: [&str; 4] = ["var", "env", "attr", "if"];
    match v {
        ComponentValue::Token(Token::Number { value, .. }) => return *value == 0.0,
        ComponentValue::Token(Token::Dimension { value, .. }) if *value >= 0.0 => {}
        ComponentValue::Function { name, .. }
            if !OTHER_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) => {}
        _ => return false,
    }
    let value = [Spanned::new(v.clone(), styloria::Span { start: 0, end: 0 })];
    check_value("outline-offset", &value) != ValueCheck::Invalid
}

/// What a `srcset` says of its images, once it is valid.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Srcset {
    pub(crate) has_widths: bool,
    /// An image with no width descriptor.
    pub(crate) has_others: bool,
    /// Each image with a width descriptor: its URL as written and the width.
    /// A width too large for `u64` is left out.
    pub(crate) widths: Vec<(String, u64)>,
}

/// HTML 4.8.4.2.1. The error says what is wrong.
pub(crate) fn srcset(v: &str) -> Result<Srcset, String> {
    let space = |c: char| c.is_ascii_whitespace();
    let mut found = Srcset::default();
    let mut seen = HashSet::new();
    let mut rest = v;
    loop {
        rest = rest.trim_start_matches(space);
        if rest.is_empty() {
            return Err("an image is missing at the end".into());
        }
        let (url, after) = rest.split_at(rest.find(space).unwrap_or(rest.len()));
        if url.starts_with(',') {
            return Err("an image is missing before a comma".into());
        }
        // A comma ends the image only at the end of the URL: `a.png,b.png` is one.
        let (url, descriptor, next) = match url.strip_suffix(',') {
            Some(url) => (url, "", Some(after)),
            None => match after.split_once(',') {
                Some((d, next)) => (url, d.trim_matches(space), Some(next)),
                None => (url, after.trim_matches(space), None),
            },
        };
        if url.ends_with(',') {
            return Err("an image is missing between two commas".into());
        }
        let width = descriptor
            .strip_suffix('w')
            .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            .map(|d| d.trim_start_matches('0'))
            .filter(|d| !d.is_empty());
        let density = match descriptor {
            "" => Some(1.0),
            d => d
                .strip_suffix('x')
                .and_then(html_float)
                .filter(|d| *d > 0.0),
        };
        let key = match (width, density) {
            (Some(w), _) => {
                found.has_widths = true;
                if let Ok(n) = w.parse::<u64>() {
                    found.widths.push((url.to_string(), n));
                }
                format!("{w}w")
            }
            (None, Some(d)) => {
                found.has_others = true;
                format!("{d}x")
            }
            (None, None) => {
                return Err(format!(
                    "\"{descriptor}\" is not a width such as \"400w\" or a density such as \"2x\""
                ));
            }
        };
        if found.has_widths && found.has_others {
            return Err("either every image has a width such as \"400w\" or none has".into());
        }
        if let Some(twice) = seen.replace(key) {
            return Err(format!("two images are for \"{twice}\""));
        }
        match next {
            Some(n) => rest = n,
            None => return Ok(found),
        }
    }
}

/// Permissions Policy § 5.1, the HTML attribute serialization.
pub(crate) fn is_permissions_policy(v: &str) -> bool {
    let mut seen = HashSet::new();
    v.split(';').all(|entry| {
        let mut words = entry.split_ascii_whitespace();
        let Some(feature) = words.next() else {
            return true;
        };
        let allowed: Vec<_> = words.collect();
        feature
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && seen.insert(feature)
            && (allowed == ["'none'"] || allowed.iter().all(|a| is_allowlist_value(a)))
    })
}

fn is_allowlist_value(v: &str) -> bool {
    if matches!(v, "*" | "'self'" | "'src'") {
        return true;
    }
    v.split_once("://").is_some_and(|(scheme, host)| {
        let host = host.strip_suffix('/').unwrap_or(host);
        !scheme.is_empty()
            && !host.is_empty()
            && !host.contains(['/', '?', '#', '@', '*', '\'', '"', ','])
            && crate::url::is_absolute(v)
            && !crate::url::has_syntax_error(v)
    })
}

/// HTML 4.13.3, "valid custom element name".
pub(crate) fn is_custom_element_name(v: &str) -> bool {
    const TAKEN: [&str; 8] = [
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    v.starts_with(|c: char| c.is_ascii_lowercase())
        && v.contains('-')
        && !v.contains(|c: char| {
            c.is_ascii_uppercase() || c.is_ascii_whitespace() || matches!(c, '\0' | '/' | '>')
        })
        && !TAKEN.contains(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn each(check: fn(&str) -> bool, ok: &[&str], bad: &[&str]) {
        for v in ok {
            assert!(check(v), "{v:?} must pass");
        }
        for v in bad {
            assert!(!check(v), "{v:?} must fail");
        }
    }

    #[test]
    fn media_query_lists() {
        each(
            is_media_query_list,
            &[
                "",
                " ",
                "all",
                "PRINT",
                "only screen and (min-width: 30em)",
                "screen, print",
                "(400px <= width <= 700px)",
                "not (color)",
                "not screen",
                "(a) and (b) and (c)",
                "(a) or (b)",
                "screen and not (color)",
                "amzn-kf8",
                "(prefers-color-scheme: dark)",
                "screen /* x */ and (color)",
                // CSS Syntax 3 §5.4.10: one trailing comma adds no entry.
                "screen,",
                "screen, ",
            ],
            &[
                "a b",
                "screen,,print",
                "screen,,",
                "screen (color)",
                "screen and",
                "and (color)",
                "(a) and (b) or (c)",
                "screen and (a) or (b)",
                "(a) (b)",
                "screen; print",
                "screen) and (a",
                "screen}",
                "max-width: 3em",
                "screen !important",
                "{}",
            ],
        );
    }

    #[test]
    fn colors() {
        each(
            is_css_color,
            &[
                "#123456",
                "#ABC",
                "red",
                "RebeccaPurple",
                "rgb(1 2 3 / 50%)",
                "color(display-p3 1.84 -0.19 0.72 / 0.6)",
                "transparent",
            ],
            &[
                "",
                "notacolor",
                "#12345",
                "inherit",
                "red blue",
                "red;",
                "1px",
                "123456",
            ],
        );
    }

    #[test]
    fn source_sizes() {
        each(
            is_source_size_list,
            &[
                "100vw",
                "0",
                "auto",
                "AUTO, 50vw",
                "(max-width: 30em) 100vw, (max-width: 50em) 50vw, calc(33vw - 100px)",
                "not (a) 1px, 2px",
                "(a) and (b) min(1px, 2vw), 2px",
                "/* x */ 1em",
            ],
            &[
                "",
                "foo",
                "50%",
                "10",
                "-1px",
                "1px,",
                "1px, 2px",
                "(a) 1px",
                "50vw, auto",
                "auto,",
                "screen 1px, 2px",
                "10foo",
                "1px 2px",
                "var(--x)",
                "1px;",
            ],
        );
        assert!(sizes_begin_with_auto("Auto, 1px") && sizes_begin_with_auto("auto"));
        assert!(!sizes_begin_with_auto("1px") && !sizes_begin_with_auto(""));
    }

    #[test]
    fn image_sets() {
        each(
            |v| srcset(v).is_ok(),
            &[
                "a.png",
                "a.png, b.png 2x",
                " a.png 1.5x , b.png 2e0x ",
                "a.png 400w, b.png 800w",
                "a.png,b.png",
                "data:image/png;base64,AAAA 2x",
                "a.png 1x,b.png 2x",
            ],
            &[
                "",
                " ",
                ",",
                "a.png,",
                "a.png 1x,",
                "a.png,, b.png 2x",
                "a.png 1x, , b.png 2x",
                "a.png 5q",
                "a.png 0w",
                "a.png -1x",
                "a.png +1x",
                "a.png 100W",
                "a.png 1x 100w",
                "a.png 100w 50h",
                "a.png, b.png 1x",
                "a.png 1.0x, b.png 1x",
                "a.png 100w, b.png 0100w",
                "a.png 100w, b.png 2x",
                "a.png 100w, b.png",
            ],
        );
        assert!(srcset("a 1w").unwrap().has_widths && srcset("a").unwrap().has_others);
    }

    #[test]
    fn permissions_policies() {
        each(
            is_permissions_policy,
            &[
                "",
                "geolocation",
                "autoplay; encrypted-media; fullscreen;",
                "camera 'none'",
                "camera *; microphone 'self' https://a.example",
                "camera https://a.example:8080/",
            ],
            &[
                "!!",
                "camera, microphone",
                "camera; camera",
                "camera self",
                "camera 'none' *",
                "camera https://a.example/b",
                "camera https://*.example",
                "camera=()",
            ],
        );
    }

    #[test]
    fn custom_element_names() {
        each(
            is_custom_element_name,
            &["plastic-button", "a-", "x-é"],
            &[
                "",
                "button",
                "Plastic-button",
                "x-B",
                "1-a",
                "font-face",
                "a-b c",
            ],
        );
    }
}
