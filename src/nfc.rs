//! SPEC-009: EPUB 2 text that is not in Unicode Normalization Form C.
//!
//! OPS 2.0.1 § 1.3.6 (content documents) and OPF 2.0.1 § 1.3.4 (the package
//! document): "it is required that Unicode Normalization Form C (NFC) be
//! used". EPUB 3 has no such rule for the text of documents.
//!
//! **The source is read, not the parsed tree.** The rule is about the
//! characters in the file, so `e&#x301;` is in NFC although its expansion is
//! not. Each run of text and each attribute value is a string of its own: a
//! combining character just after a tag would compose with the tag's `>` if
//! the file were read as one string. Comments, processing instructions and
//! the DOCTYPE are left out, as their place in the rule is unclear.

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc, is_nfc_quick};

use crate::report::{Position, Report, Severity};

/// Reports the first place in `text`, a well-formed XML document, that is not
/// in NFC. One finding per file: a program that writes one letter decomposed
/// writes them all so, and one conversion repairs the file.
pub(crate) fn check(text: &str, path: &str, rule: &'static str, report: &mut Report) {
    let Some(fault) = first_fault(text) else {
        return;
    };
    let found = &text[fault.clone()];
    let composed: String = found.nfc().collect();
    report.push_full(
        crate::ids::SPEC_009,
        Severity::Error,
        format!(
            "the text is not in Unicode Normalization Form C (NFC); the first place is \
             \"{}\", written as {} where NFC has {}",
            found.chars().take(SHOWN).collect::<String>(),
            code_points(found),
            code_points(&composed)
        ),
        path,
        Position::of_offset(text, fault.start),
        rule,
        vec![found.to_string(), composed],
    );
}

/// How many characters of one sequence a message shows.
const SHOWN: usize = 6;

fn code_points(s: &str) -> String {
    let mut out: Vec<String> = s
        .chars()
        .take(SHOWN)
        .map(|c| format!("U+{:04X}", c as u32))
        .collect();
    if s.chars().nth(SHOWN).is_some() {
        out.push("…".to_string());
    }
    out.join(" ")
}

/// Whether `c` is in NFC whatever stands around it. Everything below U+0300,
/// the first combining mark, is, and so are the dashes and quotation marks of
/// U+2010 to U+2027; asking the tables of those too cost 5% of a whole run.
fn never_at_fault(c: char) -> bool {
    c < '\u{300}'
        || ('\u{2010}'..='\u{2027}').contains(&c)
        || (canonical_combining_class(c) == 0
            && is_nfc_quick(std::iter::once(c)) == IsNormalized::Yes)
}

fn first_fault(text: &str) -> Option<std::ops::Range<usize>> {
    // Nearly every file ends here.
    if text.chars().all(never_at_fault) {
        return None;
    }
    let doctype = crate::xmlguard::doctype_span(text).map(|(whole, _)| whole);
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let until = |from: usize, end: &str| {
            rest[from..]
                .find(end)
                .map_or(rest.len(), |p| from + p + end.len())
        };
        if !rest.starts_with('<') {
            let len = rest.find('<').unwrap_or(rest.len());
            if let Some(f) = fault_in(&rest[..len]) {
                return Some(at + f.start..at + f.end);
            }
            at += len;
        } else if let Some(d) = doctype.as_ref().filter(|d| d.start == at) {
            at = d.end.max(at + 1);
        } else if rest.starts_with("<!--") {
            at += until(4, "-->");
        } else if rest.starts_with("<?") {
            at += until(2, "?>");
        } else if rest.starts_with("<![CDATA[") {
            let len = until(9, "]]>");
            if let Some(f) = fault_in(&rest[9..len]) {
                return Some(at + 9 + f.start..at + 9 + f.end);
            }
            at += len;
        } else {
            // A tag. `>` may stand inside a quoted value.
            let mut i = 1;
            loop {
                i += rest[i..].find(['"', '\'', '>'])?;
                let c = rest.as_bytes()[i];
                i += 1;
                if c == b'>' {
                    break;
                }
                let len = rest[i..].find(c as char)?;
                if let Some(f) = fault_in(&rest[i..i + len]) {
                    return Some(at + i + f.start..at + i + f.end);
                }
                i += len + 1;
            }
            at += i;
        }
    }
    None
}

/// The first sequence of `run` that NFC would change: from its base character
/// to the last mark that belongs to it.
fn fault_in(run: &str) -> Option<std::ops::Range<usize>> {
    if run.is_ascii() || is_nfc(run) {
        return None;
    }
    // Where the two first differ, then back to the base character: a wrong
    // order of marks differs at a mark.
    let differs = run
        .char_indices()
        .zip(run.nfc().map(Some).chain(std::iter::repeat(None)))
        .find(|((_, a), b)| Some(*a) != *b)
        .map(|((i, _), _)| i)?;
    let here = differs + run[differs..].chars().next()?.len_utf8();
    let start = run[..here]
        .char_indices()
        .rev()
        .find(|(_, c)| canonical_combining_class(*c) == 0)
        .map_or(0, |(i, _)| i);
    // The marks that follow, and, where the base composes with another base
    // (Hangul jamo), that one too.
    let mut end = run.len();
    for (i, c) in run[start..].char_indices().skip(1) {
        if canonical_combining_class(c) == 0 && !is_nfc(&run[start..start + i]) {
            end = start + i;
            break;
        }
    }
    Some(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(text: &str) -> Option<&str> {
        first_fault(text).map(|r| &text[r])
    }

    #[test]
    fn text_and_attribute_values_are_read() {
        assert_eq!(fault("<p>Cafe\u{301}s</p>"), Some("e\u{301}"));
        assert_eq!(
            fault("<p title='a>b' alt=\"u\u{308}\">x</p>"),
            Some("u\u{308}")
        );
        assert_eq!(fault("<p><![CDATA[e\u{301}]]></p>"), Some("e\u{301}"));
        // Characters NFC replaces, with no mark in sight.
        assert_eq!(fault("<p>a\u{2329}b</p>"), Some("\u{2329}"));
        // Marks in the wrong order on a base that composes with neither.
        assert_eq!(fault("<p>ax\u{301}\u{323}b</p>"), Some("x\u{301}\u{323}"));
        // Hangul: two base characters compose.
        assert_eq!(fault("<p>\u{1100}\u{1161}b</p>"), Some("\u{1100}\u{1161}"));
        assert_eq!(fault("<p>\u{AC00}\u{11A8}b</p>"), Some("\u{AC00}\u{11A8}"));
        // The first of several.
        assert_eq!(
            fault("<p>\u{e9}<b>c\u{327}</b>e\u{301}</p>"),
            Some("c\u{327}")
        );
    }

    /// The shortcut has to agree with the tables it skips.
    #[test]
    fn the_shortcut_holds_for_every_character_it_takes() {
        for c in ('\0'..'\u{300}').chain('\u{2010}'..='\u{2027}') {
            assert_eq!(canonical_combining_class(c), 0, "{c:?}");
            assert_eq!(is_nfc_quick(std::iter::once(c)), IsNormalized::Yes, "{c:?}");
        }
    }

    #[test]
    fn what_is_in_nfc_or_not_text_is_left_alone() {
        for ok in [
            "<p>Caf\u{e9}</p>",
            // No composed character exists.
            "<p>q\u{30C}</p>",
            // References are not expanded.
            "<p>e&#x301; &#x2329;</p>",
            // A run of its own: `>` and U+0338 would compose.
            "<p><b>a</b>\u{338}</p>",
            "<p>e<b>\u{301}</b></p>",
            "<p title=\"\u{338}\">x</p>",
            "<!-- e\u{301} --><p>x<!-- ' e\u{301} --></p>",
            "<?x e\u{301}?><p>x</p>",
            "<!DOCTYPE p [<!ENTITY e \"e\u{301}>\">]><p>x</p>",
        ] {
            assert_eq!(fault(ok), None, "{ok}");
        }
    }
}
