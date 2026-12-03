//! XML declaration / DOCTYPE / entity / encoding checks, plus a handful of
//! attribute- and element-level content-document checks. `roxmltree`
//! exposes no structured API for the XML declaration's version, DOCTYPE
//! entities, or a document's original encoding (confirmed by reading its
//! public API) — those need small hand-written raw byte/text scanners
//! (`check_raw`), same "no new dependency" style as `smil.rs`'s
//! clock-value parser and `layout.rs`'s viewport grammar, not a full
//! DTD/XML-declaration parser. The rest (`check_dom`) works off the
//! already-parsed document.

use crate::ids::*;
use crate::report::{Position, Report, Severity};
use crate::xmlext::NodeExt;
use crate::xmlext::XmlTokens;

/// The byte offset of `needle` within `haystack`, assuming `needle` is
/// literally a subslice of `haystack` (as produced by `&haystack[a..b]` or
/// `.trim_start()`/`.find()`-derived slicing, never a reallocated copy) -
/// lets the raw byte/text scans below (which work with `&str` slices, not
/// `roxmltree` nodes) still report a precise `Position` via
/// `Position::of_offset`.
fn offset_in(haystack: &str, needle: &str) -> usize {
    needle.as_ptr() as usize - haystack.as_ptr() as usize
}

/// Raw byte/text scans on a content document — independent of whether it
/// parses as well-formed XML, so these still fire even when e.g. a UTF-16
/// garbling (before the `css::decode_bytes` fix) would otherwise have
/// broken the parse.
///
/// EPUB3-only: confirmed via the real corpus that all of these checks
/// (`content-document-xhtml.feature`, under `epub3/`) don't apply to
/// EPUB2's XHTML content model, which is its own, more lenient, XHTML
/// 1.1-DTD-based spec section — an EPUB2 content document legitimately
/// declares `<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" ...>`,
/// which would otherwise be misflagged as HTM-004's "obsolete" doctype (a
/// real false positive found via the corpus, not by inspection: dozens of
/// EPUB2 fixtures across the corpus reuse exactly this doctype as their
/// standard template).
///
/// `mt` is the item's declared media type. EPUB 2's DOCTYPE rule is about
/// `application/xhtml+xml` alone: a `text/html` item is no OPS XHTML document
/// (OPS 2.0.1 § 1.4.1.2), and a `text/x-oeb1-document` one is an OEBPS 1.x
/// document with a DTD of its own. epubcheck asks it of the same one type.
pub(crate) fn check_raw(text: &str, path: &str, mt: &str, is_epub3: bool, report: &mut Report) {
    // A finding per entity reference is possible; see `LocationIndex`.
    let _positions = crate::report::LocationIndex::scope(text);
    // Entity well-formedness (RSC-016) is a basic XML concern, not an
    // EPUB-3-specific one - a real EPUB 2 fixture (an unknown named
    // entity reference) expects it too. EPUB 2 is passed the version flag
    // so its externally-declared XHTML named entities (`&nbsp;` etc.) are
    // not misflagged as undeclared.
    check_entities(text, path, is_epub3, report);

    // XML 1.0 in both versions: OPS 2.0.1 § 1.4.1.2 ("a well-formed XML
    // document (as defined by XML 1.0)"), as EPUB 3.
    check_xml_version(text, path, report);
    if !is_epub3 {
        if mt == "application/xhtml+xml" {
            check_doctype_epub2(text, path, report);
        }
        return;
    }

    check_doctype(text, path, report);
}

/// HTM-001: EPUB allows XML 1.0 and nothing else.
///
/// Lifted out of the content-document pass so the **package document** can ask
/// it too: epubcheck's `DeclarationHandler` sees every XML file it parses, and
/// a `<?xml version="1.1"?>` on the OPF draws HTM-001 there and drew nothing
/// here (measured, one book; 2 books of an external 2,798-book run).
pub(crate) fn check_xml_version(text: &str, path: &str, report: &mut Report) {
    if let Some(decl_end) = text
        .trim_start()
        .strip_prefix("<?xml")
        .and_then(|rest| rest.find("?>"))
    {
        let decl = &text.trim_start()[..decl_end + "<?xml".len() + "?>".len()];
        if decl.contains("version=\"1.1\"") || decl.contains("version='1.1'") {
            report.push_full(
                HTM_001,
                Severity::Error,
                "XML declaration must not use version 1.1",
                path,
                Position::of_offset(text, offset_in(text, decl)),
                "htm.xml_declaration.version_1_1",
                vec![],
            );
        }
    }
}

/// The standard HTML named character entities declared by the XHTML 1.0/1.1
/// (and OEB 1.2) DTDs - the union of the `HTMLlat1`, `HTMLsymbol` and
/// `HTMLspecial` entity sets. An EPUB 2 content document referencing one of
/// those DTDs (see `EPUB2_XHTML_PUBLIC_IDS`) may use any of these without an
/// internal declaration. The five XML predefined entities are intentionally
/// omitted (handled separately). Order is irrelevant; membership is by
/// linear scan over ~250 short strings, once per named reference.
///
/// Each entry carries its Unicode code point as well as its name, because
/// the table has two jobs: deciding whether a reference is legal
/// (`check_entities`) and re-declaring it so the document actually parses
/// (`declare_dtd_entities`).
const XHTML_NAMED_ENTITIES: &[(&str, u32)] = &[
    // HTMLlat1 (Latin-1 supplement)
    ("nbsp", 0x00A0),
    ("iexcl", 0x00A1),
    ("cent", 0x00A2),
    ("pound", 0x00A3),
    ("curren", 0x00A4),
    ("yen", 0x00A5),
    ("brvbar", 0x00A6),
    ("sect", 0x00A7),
    ("uml", 0x00A8),
    ("copy", 0x00A9),
    ("ordf", 0x00AA),
    ("laquo", 0x00AB),
    ("not", 0x00AC),
    ("shy", 0x00AD),
    ("reg", 0x00AE),
    ("macr", 0x00AF),
    ("deg", 0x00B0),
    ("plusmn", 0x00B1),
    ("sup2", 0x00B2),
    ("sup3", 0x00B3),
    ("acute", 0x00B4),
    ("micro", 0x00B5),
    ("para", 0x00B6),
    ("middot", 0x00B7),
    ("cedil", 0x00B8),
    ("sup1", 0x00B9),
    ("ordm", 0x00BA),
    ("raquo", 0x00BB),
    ("frac14", 0x00BC),
    ("frac12", 0x00BD),
    ("frac34", 0x00BE),
    ("iquest", 0x00BF),
    ("Agrave", 0x00C0),
    ("Aacute", 0x00C1),
    ("Acirc", 0x00C2),
    ("Atilde", 0x00C3),
    ("Auml", 0x00C4),
    ("Aring", 0x00C5),
    ("AElig", 0x00C6),
    ("Ccedil", 0x00C7),
    ("Egrave", 0x00C8),
    ("Eacute", 0x00C9),
    ("Ecirc", 0x00CA),
    ("Euml", 0x00CB),
    ("Igrave", 0x00CC),
    ("Iacute", 0x00CD),
    ("Icirc", 0x00CE),
    ("Iuml", 0x00CF),
    ("ETH", 0x00D0),
    ("Ntilde", 0x00D1),
    ("Ograve", 0x00D2),
    ("Oacute", 0x00D3),
    ("Ocirc", 0x00D4),
    ("Otilde", 0x00D5),
    ("Ouml", 0x00D6),
    ("times", 0x00D7),
    ("Oslash", 0x00D8),
    ("Ugrave", 0x00D9),
    ("Uacute", 0x00DA),
    ("Ucirc", 0x00DB),
    ("Uuml", 0x00DC),
    ("Yacute", 0x00DD),
    ("THORN", 0x00DE),
    ("szlig", 0x00DF),
    ("agrave", 0x00E0),
    ("aacute", 0x00E1),
    ("acirc", 0x00E2),
    ("atilde", 0x00E3),
    ("auml", 0x00E4),
    ("aring", 0x00E5),
    ("aelig", 0x00E6),
    ("ccedil", 0x00E7),
    ("egrave", 0x00E8),
    ("eacute", 0x00E9),
    ("ecirc", 0x00EA),
    ("euml", 0x00EB),
    ("igrave", 0x00EC),
    ("iacute", 0x00ED),
    ("icirc", 0x00EE),
    ("iuml", 0x00EF),
    ("eth", 0x00F0),
    ("ntilde", 0x00F1),
    ("ograve", 0x00F2),
    ("oacute", 0x00F3),
    ("ocirc", 0x00F4),
    ("otilde", 0x00F5),
    ("ouml", 0x00F6),
    ("divide", 0x00F7),
    ("oslash", 0x00F8),
    ("ugrave", 0x00F9),
    ("uacute", 0x00FA),
    ("ucirc", 0x00FB),
    ("uuml", 0x00FC),
    ("yacute", 0x00FD),
    ("thorn", 0x00FE),
    ("yuml", 0x00FF),
    // HTMLsymbol (Greek letters + mathematical/technical symbols)
    ("fnof", 0x0192),
    ("Alpha", 0x0391),
    ("Beta", 0x0392),
    ("Gamma", 0x0393),
    ("Delta", 0x0394),
    ("Epsilon", 0x0395),
    ("Zeta", 0x0396),
    ("Eta", 0x0397),
    ("Theta", 0x0398),
    ("Iota", 0x0399),
    ("Kappa", 0x039A),
    ("Lambda", 0x039B),
    ("Mu", 0x039C),
    ("Nu", 0x039D),
    ("Xi", 0x039E),
    ("Omicron", 0x039F),
    ("Pi", 0x03A0),
    ("Rho", 0x03A1),
    ("Sigma", 0x03A3),
    ("Tau", 0x03A4),
    ("Upsilon", 0x03A5),
    ("Phi", 0x03A6),
    ("Chi", 0x03A7),
    ("Psi", 0x03A8),
    ("Omega", 0x03A9),
    ("alpha", 0x03B1),
    ("beta", 0x03B2),
    ("gamma", 0x03B3),
    ("delta", 0x03B4),
    ("epsilon", 0x03B5),
    ("zeta", 0x03B6),
    ("eta", 0x03B7),
    ("theta", 0x03B8),
    ("iota", 0x03B9),
    ("kappa", 0x03BA),
    ("lambda", 0x03BB),
    ("mu", 0x03BC),
    ("nu", 0x03BD),
    ("xi", 0x03BE),
    ("omicron", 0x03BF),
    ("pi", 0x03C0),
    ("rho", 0x03C1),
    ("sigmaf", 0x03C2),
    ("sigma", 0x03C3),
    ("tau", 0x03C4),
    ("upsilon", 0x03C5),
    ("phi", 0x03C6),
    ("chi", 0x03C7),
    ("psi", 0x03C8),
    ("omega", 0x03C9),
    ("thetasym", 0x03D1),
    ("upsih", 0x03D2),
    ("piv", 0x03D6),
    ("bull", 0x2022),
    ("hellip", 0x2026),
    ("prime", 0x2032),
    ("Prime", 0x2033),
    ("oline", 0x203E),
    ("frasl", 0x2044),
    ("weierp", 0x2118),
    ("image", 0x2111),
    ("real", 0x211C),
    ("trade", 0x2122),
    ("alefsym", 0x2135),
    ("larr", 0x2190),
    ("uarr", 0x2191),
    ("rarr", 0x2192),
    ("darr", 0x2193),
    ("harr", 0x2194),
    ("crarr", 0x21B5),
    ("lArr", 0x21D0),
    ("uArr", 0x21D1),
    ("rArr", 0x21D2),
    ("dArr", 0x21D3),
    ("hArr", 0x21D4),
    ("forall", 0x2200),
    ("part", 0x2202),
    ("exist", 0x2203),
    ("empty", 0x2205),
    ("nabla", 0x2207),
    ("isin", 0x2208),
    ("notin", 0x2209),
    ("ni", 0x220B),
    ("prod", 0x220F),
    ("sum", 0x2211),
    ("minus", 0x2212),
    ("lowast", 0x2217),
    ("radic", 0x221A),
    ("prop", 0x221D),
    ("infin", 0x221E),
    ("ang", 0x2220),
    ("and", 0x2227),
    ("or", 0x2228),
    ("cap", 0x2229),
    ("cup", 0x222A),
    ("int", 0x222B),
    ("there4", 0x2234),
    ("sim", 0x223C),
    ("cong", 0x2245),
    ("asymp", 0x2248),
    ("ne", 0x2260),
    ("equiv", 0x2261),
    ("le", 0x2264),
    ("ge", 0x2265),
    ("sub", 0x2282),
    ("sup", 0x2283),
    ("nsub", 0x2284),
    ("sube", 0x2286),
    ("supe", 0x2287),
    ("oplus", 0x2295),
    ("otimes", 0x2297),
    ("perp", 0x22A5),
    ("sdot", 0x22C5),
    ("lceil", 0x2308),
    ("rceil", 0x2309),
    ("lfloor", 0x230A),
    ("rfloor", 0x230B),
    ("lang", 0x2329),
    ("rang", 0x232A),
    ("loz", 0x25CA),
    ("spades", 0x2660),
    ("clubs", 0x2663),
    ("hearts", 0x2665),
    ("diams", 0x2666),
    // HTMLspecial (excluding the five XML predefined entities)
    ("OElig", 0x0152),
    ("oelig", 0x0153),
    ("Scaron", 0x0160),
    ("scaron", 0x0161),
    ("Yuml", 0x0178),
    ("circ", 0x02C6),
    ("tilde", 0x02DC),
    ("ensp", 0x2002),
    ("emsp", 0x2003),
    ("thinsp", 0x2009),
    ("zwnj", 0x200C),
    ("zwj", 0x200D),
    ("lrm", 0x200E),
    ("rlm", 0x200F),
    ("ndash", 0x2013),
    ("mdash", 0x2014),
    ("lsquo", 0x2018),
    ("rsquo", 0x2019),
    ("sbquo", 0x201A),
    ("ldquo", 0x201C),
    ("rdquo", 0x201D),
    ("bdquo", 0x201E),
    ("dagger", 0x2020),
    ("Dagger", 0x2021),
    ("permil", 0x2030),
    ("lsaquo", 0x2039),
    ("rsaquo", 0x203A),
    ("euro", 0x20AC),
];

/// The five entities XML predefines, legal everywhere without a
/// declaration.
const PREDEFINED_ENTITIES: &[&str] = &["amp", "lt", "gt", "apos", "quot"];

/// The character an entity name stands for in an EPUB 2 content document:
/// one of the five XML predefines (`amp`, `lt`, `gt`, `apos`, `quot`) or of
/// the XHTML 1.x DTD entity sets (`HTMLlat1`, `HTMLsymbol`, `HTMLspecial`).
/// `name` is without the `&` and the `;`, and case matters.
///
/// This is the table [`declare_dtd_entities`] declares from, public so that a
/// program reading raw text knows what a reference means without a second
/// copy of it. It is fixed by those DTDs and is not HTML5's much larger list
/// of named references: `&nbsp;` is here, `&NewLine;` is not. In an EPUB 3
/// document only the five XML predefines are legal at all.
pub fn xhtml_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "apos" => Some('\''),
        "quot" => Some('"'),
        _ => xhtml_entity_codepoint(name).and_then(char::from_u32),
    }
}

/// The Unicode code point of a standard HTML named entity, or `None` if the
/// name isn't one.
fn xhtml_entity_codepoint(name: &str) -> Option<u32> {
    XHTML_NAMED_ENTITIES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, cp)| *cp)
}

/// One named entity reference found in a document's raw text: its byte
/// `offset` (at the `&`), its `name`, and whether it was `terminated` by
/// the required `;`.
struct EntityRef<'a> {
    offset: usize,
    name: &'a str,
    terminated: bool,
}

/// Every named entity reference in `text`, in order.
///
/// `text` must already be masked (see `mask_comments_and_cdata`). Numeric
/// character references (`&#39;`/`&#x27;`) are always well-formed and out
/// of scope — only named references (`&foo;`) are yielded.
///
/// Both the entity *check* and the entity *declaration* injection walk this
/// one scanner, so they cannot drift apart on what counts as a reference —
/// injecting a declaration for something the check would still reject (or
/// vice versa) is exactly how the two would contradict each other.
fn named_entity_refs(text: &str) -> impl Iterator<Item = EntityRef<'_>> {
    let bytes = text.as_bytes();
    let mut i = 0;
    core::iter::from_fn(move || {
        loop {
            let amp = i + text[i..].find('&')?;
            let after = &text[amp + 1..];
            if after.starts_with('#') {
                i = amp + 1;
                continue;
            }
            let name_len = after
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(after.len());
            if name_len == 0 {
                // A bare `&` - not the start of any reference. XML says this
                // is malformed, and it is the commonest error in hand-edited
                // ebooks. Yielded with an empty name so the caller reports
                // it; skipping it here is what let it fall between the two
                // checks (the parse-failure path suppresses entity errors on
                // the grounds that this scan owns them, and this scan used
                // to walk straight past). The document then failed to parse
                // and every DOM check on it was silently skipped - reported
                // by Doitsu, MobileRead #126.
                i = amp + 1;
                return Some(EntityRef {
                    offset: amp,
                    name: "",
                    terminated: false,
                });
            }
            let name = &after[..name_len];
            let terminated = bytes.get(amp + 1 + name_len) == Some(&b';');
            i = amp + 1 + name_len;
            return Some(EntityRef {
                offset: amp,
                name,
                terminated,
            });
        }
    })
}

/// A minimal, well-formedness-only entity-reference scanner. Runs on the
/// raw text regardless of whether the document parses as XML at all —
/// `roxmltree` simply fails to parse a document with a malformed or
/// undeclared entity reference (confirmed: neither of the two real corpus
/// fixtures for this parse successfully today), so this is the only place
/// these two conditions can be caught with a message naming the entity.
///
/// **Named references only.** A numeric character reference is skipped here,
/// and a malformed one (`&#;`, `&#0;`, `&#zz;`, an unterminated `&#38`) is
/// left to the parse-failure branch's generic RSC-016 — worth being explicit
/// about, because the comment this replaces claimed numeric references were
/// "always well-formed", and on the strength of that claim four such shapes
/// silently passed a whole document through unvalidated. Whatever this scan
/// does not report, that branch must; it now verifies as much rather than
/// assuming it.
fn check_entities(orig_text: &str, path: &str, is_epub3: bool, report: &mut Report) {
    let declared = declared_entity_names(orig_text);
    // An EPUB 2 XHTML content document references an external DTD (XHTML 1.1
    // or OEB 1.2) through its DOCTYPE, and that DTD declares the full set of
    // HTML named character entities (`&nbsp;`, `&eacute;`, `&copy;`, ...).
    // `roxmltree` does not resolve external DTDs, so without this every one
    // of those legitimate references would be reported as an undeclared
    // RSC-016 - a false positive epubcheck (which bundles the DTDs) never
    // emits, and painful in practice since `&nbsp;` is ubiquitous. Accept
    // the standard set only when the document actually pulls in one of those
    // DTDs via a recognized DOCTYPE. EPUB 3 keeps the strict rule: only the
    // five predefined entities plus any declared in the internal subset are
    // legal there (named references must be written as numeric ones).
    let allow_xhtml_named = !is_epub3 && has_epub2_xhtml_doctype(orig_text);
    // `&foo;` inside a comment or CDATA section is literal text, not a
    // real entity reference (confirmed via a real corpus fixture titled
    // exactly this) - mask any '&' found there so the scan below skips it,
    // without disturbing any other byte offset in the text.
    let masked = mask_comments_and_cdata(orig_text);
    for EntityRef {
        offset: amp,
        name,
        terminated,
    } in named_entity_refs(&masked)
    {
        if name.is_empty() {
            // Deliberately phrased as the fix rather than as the parser's
            // complaint ("the entity name must immediately follow the '&'"),
            // which means nothing to someone hand-editing a chapter -
            // Doitsu's suggestion, MobileRead #126.
            report.push_full(
                RSC_016,
                Severity::Fatal,
                "a bare '&' must be written as '&amp;'",
                path,
                Position::of_offset(orig_text, amp),
                "htm.entity.bare_ampersand",
                Vec::new(),
            );
        } else if !terminated {
            report.push_full(
                RSC_016,
                Severity::Fatal,
                format!("entity reference '&{name}' must end with the ';' delimiter"),
                path,
                Position::of_offset(orig_text, amp),
                "htm.entity.missing_semicolon",
                vec![name.to_string()],
            );
        } else if !PREDEFINED_ENTITIES.contains(&name)
            && !declared.iter().any(|d| d == name)
            && !(allow_xhtml_named && xhtml_entity_codepoint(name).is_some())
        {
            report.push_full(
                RSC_016,
                Severity::Fatal,
                format!("entity '{name}' was referenced, but not declared"),
                path,
                Position::of_offset(orig_text, amp),
                "htm.entity.undeclared",
                vec![name.to_string()],
            );
        }
    }
}

/// Give the parser the entity declarations the document's DOCTYPE promises,
/// by declaring them inline.
///
/// An EPUB 2 XHTML content document pulls in an external DTD that declares
/// the standard HTML named entities, and `roxmltree` never fetches an
/// external DTD. So `&nbsp;` — the single most ordinary thing in a
/// real-world EPUB 2 — fails the parse as an unknown entity, and *every*
/// DOM-based check on that document is silently skipped (issue #23: 690 of
/// 7207 content documents across a real 171-book shelf, every one of them
/// valid). Worse, the checks that did run treated the unreadable document
/// as *empty*, inventing broken-fragment errors against ids that are
/// plainly there.
///
/// Nothing needs to be fetched to fix this: the entity set is fixed and
/// known (`XHTML_NAMED_ENTITIES`), so the referenced ones are re-declared
/// in an internal subset. XML gives the internal subset precedence over the
/// external one, so a document that declares its own `&nbsp;` keeps its own
/// definition — `declared_entity_names` skips those here anyway.
///
/// **Positions.** The declarations go in immediately before the DOCTYPE's
/// own closing `>`, all on one line and adding no newline, so every *line*
/// number in the returned text still matches the original. *Columns* cannot
/// be preserved by construction — inserting text necessarily pushes
/// anything after it on the same line to the right — so the returned
/// [`DtdShift`] says exactly what to subtract, and the content-document walk
/// applies it to every finding before the report is handed out
/// (`correct_dtd_shift`). Callers that only read the DOM (an id map, say)
/// and never report a position can ignore it.
///
/// Growing text is unavoidable here: fitting the declarations inside the
/// DOCTYPE's own footprint would leave room for about three entities, and a
/// French EPUB 2 routinely uses more. Skipping the injection for the awkward
/// documents is worse still — they would go back to not parsing, which
/// silently skips every check on them, and that is the very defect this
/// function exists to fix.
///
/// Returns `text` untouched (and no shift) unless it is an EPUB 2 document
/// with a recognized XHTML/OEB DOCTYPE (see `EPUB2_XHTML_PUBLIC_IDS`) that
/// really does reference a standard named entity it hasn't declared itself.
/// In particular EPUB 3 is left strictly alone: named references other than
/// the predefined five are a genuine error there, and making them parse
/// would be papering over one.
///
/// **For a program that parses the book itself.** This is public so that a
/// tool working on the same files (a converter, a repair tool) parses EPUB 2
/// content documents exactly as the validator does, instead of keeping its
/// own copy. Map a byte range of the returned text back to `text` with
/// [`DtdShift::at`] and [`DtdShift::len`]: a range starting at or after `at`
/// moves back by `len`, a range ending at or before `at` is unchanged, and no
/// element, attribute or text node can straddle it, because the insertion is
/// inside the DOCTYPE. Offsets are into the `String` you pass in; if you
/// decoded the file from something other than UTF-8 first, mapping them to
/// the file's bytes is yours to do. What counts as a recognized DOCTYPE and
/// which entities are declared are the validator's decisions and follow the
/// spec as epubveri reads it, so they may change between releases (see
/// CHANGELOG). The EPUB 3 refusal will not: a converter that needs EPUB 3
/// named references to parse needs its own path.
pub fn declare_dtd_entities(text: String, is_epub3: bool) -> (String, Option<DtdShift>) {
    if is_epub3 || !has_epub2_xhtml_doctype(&text) {
        return (text, None);
    }
    let declared = declared_entity_names(&text);
    let masked = mask_comments_and_cdata(&text);
    let mut needed: Vec<&str> = Vec::new();
    for r in named_entity_refs(&masked) {
        if r.terminated
            && !PREDEFINED_ENTITIES.contains(&r.name)
            && !declared.iter().any(|d| d == r.name)
            && !needed.contains(&r.name)
            && xhtml_entity_codepoint(r.name).is_some()
        {
            needed.push(r.name);
        }
    }
    if needed.is_empty() {
        return (text, None);
    }
    let mut decls = String::new();
    for name in &needed {
        let cp = xhtml_entity_codepoint(name).expect("filtered to known entities above");
        decls.push_str(&format!("<!ENTITY {name} \"&#{cp};\">"));
    }
    let Some((doctype, subset)) = doctype_span(&text) else {
        return (text, None);
    };
    let dt_start = offset_in(&text, doctype);
    let (at, decls) = match subset.map(|r| r.end) {
        // An internal subset is already there - add ours to it, rather
        // than opening a second (illegal) one. The position is the
        // scanner's answer, not a `rfind(']')`: a public identifier is
        // free to contain a `]`, and inserting at one would land inside
        // the literal.
        Some(close) => (dt_start + close, decls),
        None => (dt_start + doctype.len() - 1, format!("[{decls}]")),
    };
    // Where the insertion lands in the *original* text - that is the line
    // whose columns move, and everything at a greater column on it moves by
    // exactly the inserted width.
    let anchor = Position::of_offset(&text, at);
    let shift = DtdShift {
        at,
        len: decls.len(),
        line: anchor.line,
        after_column: anchor.column,
        chars: decls.chars().count() as u32,
    };
    let mut out = String::with_capacity(text.len() + decls.len());
    out.push_str(&text[..at]);
    out.push_str(&decls);
    out.push_str(&text[at..]);
    (out, Some(shift))
}

/// Where `declare_dtd_entities` inserted its declarations, and how far that
/// moved what follows: in bytes, for a caller mapping ranges back to the
/// original text, and in columns, for the positions epubveri reports.
///
/// Only a single line is ever affected (the one holding the DOCTYPE's
/// closing `>`), and only its columns: the injection adds no newline, so
/// line numbers are already exact everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DtdShift {
    /// The byte offset in the original text where the declarations went in.
    pub at: usize,
    /// How many bytes went in there.
    pub len: usize,
    /// The 1-based line the declarations were inserted into.
    line: u32,
    /// Columns strictly greater than this, on that line, moved right.
    after_column: u32,
    /// How far they moved, in chars (positions count chars, not bytes).
    chars: u32,
}

/// Undo a [`DtdShift`] across the findings a content document produced, so
/// every reported position describes the file the author actually has rather
/// than the augmented text epubveri parsed.
///
/// This matters beyond tidiness: downstream repair tools (epubsana) locate
/// nodes by the position epubveri reports and edit the file in place. A
/// column that is right for our parser and wrong for the file on disk is
/// worse than no column at all.
pub(crate) fn correct_dtd_shift(messages: &mut [crate::report::Message], path: &str, s: DtdShift) {
    for m in messages {
        if m.location.as_deref() == Some(path)
            && let Some(p) = m.position.as_mut()
            && p.line == s.line
            && p.column > s.after_column
        {
            p.column -= s.chars;
        }
    }
}

/// Blanks out (with spaces, preserving every other byte offset) any '&'
/// found inside `<!-- -->` comments or `<![CDATA[ ]]>` sections, so
/// `check_entities`'s scan never mistakes literal comment/CDATA text for a
/// real entity reference.
fn mask_comments_and_cdata(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    for (open, close) in [("<!--", "-->"), ("<![CDATA[", "]]>")] {
        let mut i = 0;
        while let Some(rel) = text[i..].find(open) {
            let start = i + rel + open.len();
            let Some(end_rel) = text[start..].find(close) else {
                break;
            };
            let end = start + end_rel;
            for b in &mut out[start..end] {
                if *b == b'&' {
                    *b = b' ';
                }
            }
            i = end + close.len();
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Entity names declared in the DOCTYPE's internal subset
/// (`<!ENTITY name "...">`), so a legitimately custom-declared entity
/// reference isn't misflagged as unknown.
fn declared_entity_names(text: &str) -> Vec<String> {
    // Bounded by the DOCTYPE, via the same scanner `declare_dtd_entities`
    // uses - see `doctype_span`. Searching the document for a `[` instead
    // was the #25 bug, and it is not harmless here either: a document with
    // no internal subset but a `[1]` in its body would have that body text
    // scanned as if it were the subset, and a subset holding a quoted `]`
    // (`<!ENTITY x "]">`) would be cut short, so a genuinely declared entity
    // would be missed and reported as an undeclared fatal.
    let Some((doctype, Some(range))) = doctype_span(text) else {
        return Vec::new();
    };
    let subset = &doctype[range];
    let mut names = Vec::new();
    let mut i = 0;
    while let Some(rel) = subset[i..].find("<!ENTITY") {
        let rest = subset[i + rel + "<!ENTITY".len()..].trim_start();
        let name_len = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
        if name_len > 0 {
            names.push(rest[..name_len].to_string());
        }
        i += rel + "<!ENTITY".len();
    }
    names
}

/// Finds the full `<!DOCTYPE ...>` declaration, correctly skipping past
/// any `>` inside an internal subset (`[...]`) to find the declaration's
/// *own* closing `>`.
/// The `<!DOCTYPE ...>` declaration, plus the extent of its internal subset
/// (the range *between* the brackets, relative to the declaration's start)
/// if it has one.
///
/// Read by [`crate::xmlguard::doctype_span`], the lexer the parse guard uses,
/// rather than searched for, because every shortcut here has a
/// counterexample in a real book or a hostile one:
///
/// - The declaration's own `>` is not the first `>` after it: an internal
///   subset is full of them (`<!ENTITY nbsp "&#160;">`). So `>` only ends
///   the declaration at subset depth 0.
/// - A `[` is only the subset's opener if it comes *before* the declaration
///   has ended. Searching the rest of the document for one finds the `[1]`
///   footnote marker three chapters down and swallows everything in between
///   (issue #25: that over-capture made `declare_dtd_entities` inject entity
///   declarations into the middle of the body, breaking 11 real books).
/// - Neither bracket counts inside a quoted literal — a public identifier
///   may contain anything.
/// - Only the prolog holds a DOCTYPE, and a comment or processing
///   instruction may hold anything. Searching for `<!DOCTYPE` found one
///   quoted in a comment ahead of the real one, and a quote inside a subset
///   comment ran the scan past the subset's end; either way a declared
///   entity was then reported as undeclared.
fn doctype_span(text: &str) -> Option<(&str, Option<std::ops::Range<usize>>)> {
    let (span, subset) = crate::xmlguard::doctype_span(text)?;
    let start = span.start;
    Some((&text[span], subset.map(|r| r.start - start..r.end - start)))
}

/// Finds the full `<!DOCTYPE ...>` declaration - see [`doctype_span`].
fn extract_doctype(text: &str) -> Option<&str> {
    doctype_span(text).map(|(d, _)| d)
}

/// EPUB 2's own DOCTYPE rule for XHTML content documents - the *opposite*
/// polarity from EPUB 3's `check_doctype` (any PUBLIC id is obsolete
/// there), confirmed via three real fixtures: EPUB 2's content model is
/// XHTML-1.1-DTD-based, so the DOCTYPE must carry a recognized XHTML/OEB
/// PUBLIC identifier - a missing one (a bare HTML5-style `<!DOCTYPE
/// html>`) or an unrecognized/malformed one (a typo'd "1.1/EN" missing a
/// slash, or a nonsense "FOO") is HTM-004.
/// The PUBLIC identifiers whose external DTDs (XHTML 1.1, OEB 1.2 Document)
/// an EPUB 2 XHTML content document legitimately references. Both DTDs
/// declare the full set of standard HTML named character entities, so a
/// document carrying one of these DOCTYPEs may use `&nbsp;` and friends
/// without an internal `<!ENTITY>` declaration (see `check_entities`).
/// The PUBLIC identifiers epubcheck *accepts* on an EPUB 2 content document.
/// Anything else is HTM-004 - its `DeclarationHandler` compares against
/// `-//W3C//DTD XHTML 1.1//EN` exactly.
const EPUB2_XHTML_PUBLIC_IDS: [&str; 2] = [
    "-//W3C//DTD XHTML 1.1//EN",
    "+//ISBN 0-9673008-1-9//DTD OEB 1.2 Document//EN",
];

/// The PUBLIC identifiers whose DTD *declares the HTML named entities*
/// (`&nbsp;`, `&eacute;`, …) - a different question from whether the doctype
/// is the one EPUB 2 wants, and previously answered with the same list.
///
/// Conflating the two meant an XHTML 1.0 book got a **fatal** RSC-016 per
/// `&nbsp;`, and, because the document then failed to parse, was dropped from
/// every DOM check: one real book had 15 fatals and 1 other finding on a file
/// whose siblings each produced ~300. Found on a real book added to the shelf
/// 2026-07-26.
///
/// **CORRECTION (2026-08-04): the reason originally given here was wrong, and
/// this list is now a deliberate divergence rather than a match.** It read:
/// "epubcheck bundles `xhtml1-strict.dtd` and `xhtml1-transitional.dtd`
/// alongside the 1.1 and OEB ones, so it resolves `&nbsp;` in an XHTML 1.0
/// document perfectly well". It does bundle them — but it does *not* resolve
/// the entity. Verified against epubcheck 5.3.0 with a minimal book (XHTML
/// 1.0 Strict doctype, one `&nbsp;`): it emits HTM-004 *and* `FATAL(RSC-016)
/// The entity "nbsp" was referenced, but not declared`. We emit only HTM-004.
///
/// Keeping our behaviour, for now, is a judgement rather than an oversight:
/// the divergence is a *false negative* (the safe direction), matching would
/// mean emitting the heaviest verdict there is on a book most reading systems
/// render fine, and the blast radius is one book in 83 on the shelf. Revisit
/// if a user reports the disagreement — the trade is compatibility against a
/// fatal, and that is the owner's call, not a code-comment's.
///
/// Frameset is deliberately absent: epubcheck does not bundle that DTD
/// either, so it could not resolve those entities.
const DTD_DECLARES_NAMED_ENTITIES: [&str; 4] = [
    "-//W3C//DTD XHTML 1.1//EN",
    "+//ISBN 0-9673008-1-9//DTD OEB 1.2 Document//EN",
    "-//W3C//DTD XHTML 1.0 Strict//EN",
    "-//W3C//DTD XHTML 1.0 Transitional//EN",
];

/// True when the document's DOCTYPE carries a recognized EPUB 2 XHTML/OEB
/// PUBLIC identifier - i.e. it pulls in an external DTD that declares the
/// standard HTML named entities.
fn has_epub2_xhtml_doctype(text: &str) -> bool {
    doctype_ids(text)
        .0
        .is_some_and(|p| DTD_DECLARES_NAMED_ENTITIES.contains(&p.as_str()))
}

fn check_doctype_epub2(text: &str, path: &str, report: &mut Report) {
    let Some(doctype) = extract_doctype(text) else {
        return;
    };
    if !doctype_ids(text)
        .0
        .is_some_and(|p| EPUB2_XHTML_PUBLIC_IDS.contains(&p.as_str()))
    {
        report.push_full(
            HTM_004,
            Severity::Error,
            "DOCTYPE does not have a recognized XHTML PUBLIC identifier",
            path,
            Position::of_offset(text, offset_in(text, doctype)),
            "htm.doctype.epub2_unrecognized_public_id",
            Vec::new(),
        );
    }
}

fn check_doctype(text: &str, path: &str, report: &mut Report) {
    let Some(doctype) = extract_doctype(text) else {
        return;
    };
    match doctype_ids(text) {
        (Some(_), _) => report.push_full(
            HTM_004,
            Severity::Error,
            "DOCTYPE has an obsolete PUBLIC identifier",
            path,
            Position::of_offset(text, offset_in(text, doctype)),
            "htm.doctype.epub3_obsolete_public_id",
            Vec::new(),
        ),
        // EPUB 3.3 § 3.9: a document type declaration may reference only an
        // identifier appendix B lists for the media type, and it lists none
        // for XHTML. `about:legacy-compat` is HTML's own DOCTYPE legacy
        // string, which names no DTD; epubcheck accepts it too.
        (None, Some(system)) if system != "about:legacy-compat" => report.push_full(
            HTM_004,
            Severity::Error,
            format!("DOCTYPE must not have the external identifier '{system}'"),
            path,
            Position::of_offset(text, offset_in(text, doctype)),
            "htm.doctype.epub3_system_id",
            vec![system.to_string()],
        ),
        _ => {}
    }
    // The subset comes from the scanner, not from `find('[')`/`rfind(']')`
    // over the declaration: a public identifier may contain either bracket,
    // and locating the subset by searching for them is the mistake #25 was
    // made of.
    if let Some((doctype, Some(range))) = doctype_span(text) {
        let subset = &doctype[range];
        for (i, _) in subset.match_indices("<!ENTITY") {
            let rest = &subset[i..];
            let Some(end) = rest.find('>') else { continue };
            let decl = &rest[..end];
            if decl.contains("SYSTEM") || decl.contains("PUBLIC") {
                report.push_full(
                    HTM_003,
                    Severity::Error,
                    "entity is declared external (SYSTEM/PUBLIC)",
                    path,
                    Position::of_offset(text, offset_in(text, decl)),
                    "htm.entity.external",
                    vec![],
                );
            }
        }
    }
}

/// A DOCTYPE in the OPF only makes sense if its declared root name matches
/// the OPF's own root element, `package`. Confirmed via the real corpus:
/// the legacy OEB 1.2 `<!DOCTYPE package PUBLIC "...OEB 1.2 Package//EN" ...>`
/// is explicitly *valid* (root name "package" matches), while
/// `<!DOCTYPE html PUBLIC "...OEB 1.2 Document//EN" ...>` is invalid (root
/// name "html" doesn't match) — the PUBLIC identifier itself isn't what's
/// being judged, just whether the declared root is sane for this document.
pub(crate) fn check_opf_doctype(text: &str, opf_path: &str, report: &mut Report) {
    let Some(start) = text.find("<!DOCTYPE") else {
        return;
    };
    let after = text[start + "<!DOCTYPE".len()..].trim_start();
    let root_name = after
        .split(|c: char| c.is_whitespace() || c == '>' || c == '[')
        .next()
        .unwrap_or("");
    let (public_id, system_id) = doctype_ids(text);

    // **The gate is "does it declare an identifier at all", and it was
    // missing.** `DeclarationHandler`:76 enters this check only when
    // `publicId != null || systemId != null`, so a bare `<!DOCTYPE html>` on a
    // package document says nothing there and drew HTM-009 here - a false
    // positive nobody had reported, found while closing the miss below.
    if public_id.is_none() && system_id.is_none() {
        return;
    }
    // OEB 1.2's package DTD is the one legacy spelling epubcheck lets through,
    // and either identifier may be absent. Anything else - including a
    // correct root name with somebody else's DTD, which is what an external
    // 2,798-book run caught us accepting - is HTM-009.
    const OEB12_PUBLIC: &str = "+//ISBN 0-9673008-1-9//DTD OEB 1.2 Package//EN";
    const OEB12_SYSTEM: &str = "http://openebook.org/dtds/oeb-1.2/oebpkg12.dtd";
    let allowed = root_name == "package"
        && public_id.as_deref().is_none_or(|p| p == OEB12_PUBLIC)
        && system_id.is_none_or(|s| s == OEB12_SYSTEM);
    if !allowed {
        report.push_full(
            HTM_009,
            Severity::Error,
            format!("the OPF document's DOCTYPE '{root_name}' is not a legacy OEB 1.2 package"),
            opf_path,
            Position::of_offset(text, offset_in(text, root_name)),
            "htm.doctype.not_oeb12_package",
            vec![root_name.to_string()],
        );
    }
}

/// The PUBLIC and SYSTEM identifiers of a `<!DOCTYPE …>`, if it has them.
///
/// The public one is normalized as XML 1.0 § 4.2.2 requires before any match:
/// "all strings of white space in the public identifier MUST be normalized to
/// single space characters (#x20), and leading and trailing white space MUST
/// be removed". A DOCTYPE wrapped inside the literal names the same DTD.
///
/// `PUBLIC "pub" "sys"` yields both; `SYSTEM "sys"` yields the system one
/// alone; a bare `<!DOCTYPE name>` yields neither. Quoting may be single or
/// double, as XML allows.
fn doctype_ids(text: &str) -> (Option<String>, Option<&str>) {
    let Some(doctype) = extract_doctype(text) else {
        return (None, None);
    };
    // Stop at an internal subset, whose contents may hold quotes of their own.
    let head = doctype.split_once('[').map_or(doctype, |(h, _)| h);
    let quoted = |from: usize| -> Option<(&str, usize)> {
        let rest = &head[from..];
        let q = rest.find(['"', '\''])?;
        let delim = rest[q..].chars().next()?;
        let body = &rest[q + delim.len_utf8()..];
        let end = body.find(delim)?;
        Some((
            &body[..end],
            from + q + delim.len_utf8() + end + delim.len_utf8(),
        ))
    };
    if let Some(i) = head.find("PUBLIC") {
        let Some((public_id, after)) = quoted(i + "PUBLIC".len()) else {
            return (None, None);
        };
        let public_id = public_id.xml_tokens().collect::<Vec<_>>().join(" ");
        return (Some(public_id), quoted(after).map(|(s, _)| s));
    }
    if let Some(i) = head.find("SYSTEM") {
        return (None, quoted(i + "SYSTEM".len()).map(|(s, _)| s));
    }
    (None, None)
}

/// HTM-004 on an NCX whose DOCTYPE is not the NCX 2005-1 one.
///
/// `DeclarationHandler`:99-107, for `application/x-dtbncx+xml` at EPUB 2:
/// the PUBLIC identifier must be exactly `-//NISO//DTD ncx 2005-1//EN`, and
/// only then is the SYSTEM identifier compared with the DAISY URL. Either
/// mismatch is HTM-004, and an absent identifier counts as a mismatch — but
/// **no DOCTYPE at all says nothing**, because the handler fires on the
/// declaration.
///
/// Four spellings measured against epubcheck 5.3.0, one book each: the exact
/// pair is silent; the XHTML 1.1 identifiers, a `SYSTEM`-only declaration and
/// a bare `<!DOCTYPE ncx>` are each HTM-004; and no declaration is silent.
pub(crate) fn check_ncx_doctype(text: &str, ncx_path: &str, report: &mut Report) {
    const NCX_PUBLIC: &str = "-//NISO//DTD ncx 2005-1//EN";
    const NCX_SYSTEM: &str = "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd";
    let Some(doctype) = extract_doctype(text) else {
        return;
    };
    let (public_id, system_id) = doctype_ids(text);
    if public_id.as_deref() == Some(NCX_PUBLIC) && system_id == Some(NCX_SYSTEM) {
        return;
    }
    report.push_full(
        HTM_004,
        Severity::Error,
        "the NCX's DOCTYPE is not the NCX 2005-1 one",
        ncx_path,
        Position::of_offset(text, offset_in(text, doctype)),
        "htm.doctype.ncx_unrecognized",
        Vec::new(),
    );
}

const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
const SSML_NS: &str = "http://www.w3.org/2001/10/synthesis";

/// Legitimate w3.org/idpf.org namespaces content documents actually use
/// (XHTML itself, EPUB's own `epub:` ops namespace, XML/XLink, SVG,
/// MathML) — HTM-054 is about *custom* attributes impersonating a
/// w3.org/idpf.org affiliation, not these standard, expected ones.
const KNOWN_NAMESPACES: [&str; 8] = [
    XHTML_NS,
    "http://www.idpf.org/2007/ops",
    // XML Events, which `epub:trigger` uses for `ev:observer`/`ev:event`
    // (schema/30/mod/epub-trigger.rnc declares the namespace itself).
    // Missing here, every one of those attributes drew HTM-054 "reserved
    // namespace" - Doitsu, MobileRead #161.
    "http://www.w3.org/2001/xml-events",
    "http://www.w3.org/XML/1998/namespace",
    "http://www.w3.org/1999/xlink",
    SSML_NS,
    "http://www.w3.org/2000/svg",
    "http://www.w3.org/1998/Math/MathML",
];

/// Presentational attributes HTML5 removed and epubcheck rejects (RSC-005)
/// wherever they appear - none is valid on any element, so they're matched on
/// every host. `alink`, `link`, `vlink`, `text`, `bgcolor` and `background` are
/// HTML4 `<body>` attributes (HTML's obsolete-features list names them there
/// together; `bgcolor` and `background` also sat on tables), `clear` an HTML4
/// `<br>` attribute. No XHTML element defines any of them, in the EPUB 3 grammar
/// or in OPS 2.0.1's (epubcheck's XHTML 1.1 `legacy.rng` declares several, but
/// no driver includes it); `background` is a MathML attribute only, and this
/// pass reads the XHTML namespace only.
///
/// The first four were reported by the grammar alone, under
/// `opf.content_document.schema_violation`, until epubsana's
/// `fix.body_link_colors` asked why `alink` was not with `link` and `vlink`
/// (2026-11-22). Same id, severity and count either way: the grammar's
/// finding is dropped where this one fired (`opf.rs`, `htm.obsolete_attribute`).
const OBSOLETE_GLOBAL_ATTRS: &[&str] = &[
    "alink",
    "background",
    "bgcolor",
    "clear",
    "link",
    "text",
    "vlink",
];

/// Obsolete-on-their-host attributes that stay *valid on other elements*, so
/// they can't be denied globally (`width` is still valid on
/// `<img>`/`<canvas>`/..., `size` on `<input>`/`<select>`) - epubcheck rejects
/// them only on the legacy host. Flagged in *both* content-model versions.
const OBSOLETE_HOST_ATTRS: &[(&str, &[&str])] = &[("hr", &["width", "size"])];

/// Host-specific obsolete attributes epubcheck rejects only under the EPUB 2
/// content model. `name` on `<a>` is the case that matters: epubcheck's XHTML5
/// (EPUB 3) schema still permits it, while its OPS 2.0.1 (EPUB 2) content model
/// rejects it - so flagging it in EPUB 3 would over-report against epubcheck
/// (verified against Doitsu's paired EPUB 2 / EPUB 3 output, #107).
const OBSOLETE_HOST_ATTRS_EPUB2: &[(&str, &[&str])] = &[("a", &["name"])];

/// Obsolete/presentational HTML attributes epubcheck flags as RSC-005
/// (MobileRead #107 / issue #30). The RELAX NG grammar's attribute handling
/// couldn't stand in for this when it was written: a globally-invalid attribute
/// aborted the whole element's content model on the first hit (`<body vlink
/// link>` yielded a single message and nothing below it). That no longer holds
/// (2026-11-22: `<body alink>` followed by a later bad attribute draws both,
/// in both versions, as epubcheck does); what still holds is that the rule key
/// is what epubsana dispatches on, and the host-specific ones stay valid on other
/// elements, so a global denial would misfire on the near-universal
/// `<meta name>`/`<img width>`. A direct per-attribute pass reports every
/// occurrence at its own element, matching epubcheck's one-message-per-attribute
/// output. Which attributes count is version-sensitive (see the tables above).
pub(crate) fn check_obsolete_attrs(
    d: &roxmltree::Document,
    path: &str,
    is_epub3: bool,
    report: &mut Report,
) {
    let host_lookup = |table: &'static [(&str, &[&str])], el: &str| -> &'static [&'static str] {
        table
            .iter()
            .find(|(name, _)| *name == el)
            .map(|(_, attrs)| *attrs)
            .unwrap_or(&[])
    };
    for node in d.descendants().filter(|n| n.is_element()) {
        if node.tag_name().namespace() != Some(XHTML_NS) {
            continue;
        }
        let el = node.tag_name().name();
        let host_attrs = host_lookup(OBSOLETE_HOST_ATTRS, el);
        let host_attrs_v2: &[&str] = if is_epub3 {
            &[]
        } else {
            host_lookup(OBSOLETE_HOST_ATTRS_EPUB2, el)
        };
        for attr in node.attributes() {
            if attr.namespace().is_some() {
                continue;
            }
            let name = attr.name();
            if OBSOLETE_GLOBAL_ATTRS.contains(&name)
                || host_attrs.contains(&name)
                || host_attrs_v2.contains(&name)
            {
                report.push_node_attr(
                    RSC_005,
                    Severity::Error,
                    format!("attribute \"{name}\" not allowed here"),
                    path,
                    node,
                    attr,
                    "htm.obsolete_attribute",
                    vec![name.to_string()],
                );
            }
        }
    }
}

/// EPUB 2's own content-document DOM rules - the opposite scope from
/// `check_dom` below (EPUB 2 only, not EPUB 3): no HTML5-only elements,
/// no custom-namespaced attributes at all (XHTML 1.1 is closed, unlike
/// EPUB 3's HTML5-based, more extensible profile), and `<a>` may never
/// nest another `<a>` (all three confirmed via dedicated real fixtures).
pub(crate) fn check_dom_epub2(d: &roxmltree::Document, path: &str, report: &mut Report) {
    // OPS 2.0.1 § 2.3.7: a `noscript` "must appear after the closing tag of
    // the script it is associated with". Which script that is goes unsaid, so
    // only the case true for every reading is reported: a `noscript` with no
    // `script` before it and one after it, whose script can only come later.
    let is_xhtml = |n: &roxmltree::Node, name: &str| {
        n.is_element() && n.tag_name().namespace() == Some(XHTML_NS) && n.tag_name().name() == name
    };
    let has_script = d.descendants().any(|n| is_xhtml(&n, "script"));
    let mut script_seen = false;
    for node in d.descendants() {
        if is_xhtml(&node, "script") {
            script_seen = true;
        } else if is_xhtml(&node, "noscript") && has_script && !script_seen {
            report.push_node(
                RSC_005,
                Severity::Error,
                "a \"noscript\" element must come after the script it belongs to",
                path,
                node,
                "htm.epub2_dom.noscript_before_script",
                Vec::new(),
            );
        }
    }
    for node in d.descendants().filter(|n| n.is_element()) {
        // **Custom-namespaced attributes are the content model's business,
        // not this walk's.** XHTML 1.1's attribute lists are closed and our
        // EPUB 2 grammar matches attributes by namespace as well as name, so
        // it already rejects them — including the case this check looked
        // written for, a foreign attribute whose *local* name is a legal one
        // (`foo:class`), which was probed rather than assumed. Reporting here
        // as well gave two RSC-005 per attribute against epubcheck's one, on
        // `custom-ns-attr-error.xhtml`.
        if node.tag_name().namespace() == Some(XHTML_NS) && node.tag_name().name() == "a" {
            let nested = node.descendants().skip(1).any(|d| {
                d.is_element()
                    && d.tag_name().namespace() == Some(XHTML_NS)
                    && d.tag_name().name() == "a"
            });
            if nested {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "The \"a\" element cannot contain any nested \"a\" elements",
                    path,
                    node,
                    "htm.epub2_dom.nested_anchor",
                    Vec::new(),
                );
            }
        }
    }
    // Bare text directly in `<body>` (and any other block-only element) is an
    // EPUB 2 content-model error, but it's now caught by the EPUB 2 RELAX NG
    // grammar (schemas/xhtml.rng, added in 0.5.13/#24), which supersedes the
    // hand-coded check that used to live here. Keeping both double-reported the
    // same stray text (Doitsu, MobileRead #100); the grammar is the single
    // source of truth for the content model.
}

/// DOM/attribute-level checks on an already-parsed content document.
/// EPUB3-only, same reasoning as `check_raw` above (all confirmed from the
/// `epub3/06-content-document/content-document-xhtml.feature` section).
pub(crate) fn check_dom(d: &roxmltree::Document, path: &str, is_epub3: bool, report: &mut Report) {
    // Obsolete/presentational attributes are rejected in both content-model
    // versions (with a version-sensitive set), so this runs before the EPUB
    // 3-only gate below (#107 / #30).
    check_obsolete_attrs(d, path, is_epub3, report);
    if !is_epub3 {
        return;
    }
    for node in d.descendants().filter(|n| n.is_element()) {
        // `<input type="image">` needs a non-empty `alt`, and neither half was
        // checked (#109, noticed while probing #107's `input@src`).
        //
        // **Checked here rather than in the grammar, deliberately.** epubcheck
        // splits `<input>` into one element definition per `type` value, so
        // the requirement falls out of `input.image.attrs`; reproducing that
        // split would be a large change to reach one rule, and our RELAX NG
        // engine reports a missing required attribute without naming it —
        // `element "input" is missing a required attribute` against
        // epubcheck's `missing required attribute "alt"`. Naming it is the
        // whole diagnosis. A required attribute carrying a value constraint
        // would also meet the double-blame in #123.
        //
        // The boundary was probed rather than read, one book per shape:
        // `type="image"` with no `alt` is the missing-attribute message,
        // `alt=""` is the invalid-value one, `alt="a"` is clean, and
        // `type="text"` is clean whatever else it carries. `src` is not
        // required.
        //
        // EPUB 3 only by its position in this function, and correctly so:
        // OPS 2.0.1 does not include the Forms module at all, so an EPUB 2
        // `<input>` is already rejected outright by the element vocabulary.
        if node.tag_name().namespace() == Some(XHTML_NS)
            && node.tag_name().name() == "input"
            && node
                .attr_no_ns("type")
                .is_some_and(|t| crate::xmlext::trim_xml_space(t) == "image")
        {
            match node.attr_no_ns("alt") {
                None => report.push_full(
                    RSC_005,
                    Severity::Error,
                    "element \"input\" missing required attribute \"alt\"",
                    path,
                    Position::of(node),
                    "htm.input_image.alt_missing",
                    vec![],
                ),
                Some("") => report.push_full(
                    RSC_005,
                    Severity::Error,
                    "value of attribute \"alt\" is invalid; must be a string with at least 1 character",
                    path,
                    Position::of(node),
                    "htm.input_image.alt_empty",
                    vec![],
                ),
                Some(_) => {}
            }
        }
        if node.tag_name().namespace() == Some(XHTML_NS)
            && matches!(node.tag_name().name(), "base" | "embed" | "rp")
        {
            report.push_full(
                HTM_055,
                Severity::Usage,
                format!("'{}' is a discouraged construct", node.tag_name().name()),
                path,
                Position::of(node),
                "htm.element.discouraged",
                vec![node.tag_name().name().to_string()],
            );
        }

        for attr in node.attributes() {
            match attr.namespace() {
                Some(ns) if ns == SSML_NS && attr.name() == "ph" => {
                    if crate::xmlext::is_xml_blank(attr.value()) {
                        report.push_full(
                            HTM_007,
                            Severity::Warning,
                            "ssml:ph should not be empty",
                            path,
                            Position::of(node),
                            "htm.ssml.ph_empty",
                            vec![],
                        );
                    }
                }
                Some(ns) if !KNOWN_NAMESPACES.contains(&ns) && reserved_namespace_host(ns) => {
                    report.push_full(
                        HTM_054,
                        Severity::Error,
                        format!("attribute uses a reserved namespace '{ns}'"),
                        path,
                        Position::of(node),
                        "htm.attribute.reserved_namespace",
                        vec![ns.to_string()],
                    );
                }
                None => {
                    if let Some(rest) = attr.name().strip_prefix("data-")
                        && !is_valid_data_attr_suffix(rest)
                    {
                        report.push_full(
                            HTM_061,
                            Severity::Error,
                            format!("'data-{rest}' is not a valid data-* attribute name"),
                            path,
                            Position::of(node),
                            "htm.attribute.invalid_data_name",
                            vec![rest.to_string()],
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

fn reserved_namespace_host(uri: &str) -> bool {
    let after_scheme = uri.split("://").nth(1).unwrap_or(uri);
    let host = after_scheme.split('/').next().unwrap_or(after_scheme);
    host == "w3.org"
        || host.ends_with(".w3.org")
        || host == "idpf.org"
        || host.ends_with(".idpf.org")
}

pub(crate) fn is_valid_data_attr_suffix(rest: &str) -> bool {
    !rest.is_empty() && !rest.starts_with('-') && !rest.chars().any(|c| c.is_ascii_uppercase())
}

/// Whether an unnamespaced attribute name has the `data-*` shape (#35, part
/// of the #31 attribute-allowlist epic). `data-*` is genuinely open-ended -
/// any suffix is a legal custom-data attribute - so RELAX NG's name classes
/// can't enumerate it (no prefix wildcard exists in the grammar). Used to
/// suppress an RSC-005 "attribute not allowed" finding the content-model
/// schema would otherwise produce once #36 removes the permissive wildcard
/// that grants it today; a *malformed* `data-*` name (caught by
/// `is_valid_data_attr_suffix` above) is left to `HTM-061`, which already
/// reports it more precisely - this check is deliberately name-shape-only,
/// not also re-validating the suffix, so the two checks don't double-report
/// the same malformed attribute.
pub(crate) fn is_data_attribute_name(name: &str) -> bool {
    name.starts_with("data-")
}

/// The HTML5 `<time datetime>` microsyntax - reverse-engineered directly
/// from the real corpus's exhaustive valid/invalid fixture pairs (not from
/// memory of the spec text), since several of its rules are non-obvious:
/// the separator between date and time may be either "T" or a literal
/// space; an offset may be "+HHMM" or "+HH:MM" but never combined with a
/// trailing "Z"; a fractional-seconds part (in a plain time, a global
/// date-time, or a duration) is capped at 1-3 digits even though nothing
/// else here is digit-count-limited; and a "duration" string has two
/// entirely different valid shapes - an ISO-8601-like "P...T..." form, or
/// a bare whitespace-separated sequence of "<number><unit>" components
/// with no "P"/"T" markers at all (both are exercised by real fixtures).
pub(crate) fn is_valid_html5_datetime(s: &str) -> bool {
    let s = crate::xmlext::trim_xml_space(s);
    if s.is_empty() || !s.is_ascii() {
        return false;
    }
    is_valid_year(s)
        || is_valid_month(s)
        || is_valid_date(s)
        || is_valid_yearless_date(s)
        || is_valid_time(s)
        || is_valid_week(s)
        || is_valid_global_datetime(s)
        || is_valid_duration(s)
}

fn all_digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
}

fn digit_range(s: &str, lo: u32, hi: u32) -> bool {
    all_digits(s, 2) && s.parse::<u32>().is_ok_and(|n| n >= lo && n <= hi)
}

fn is_valid_year(s: &str) -> bool {
    all_digits(s, 4)
}

fn is_valid_month(s: &str) -> bool {
    let Some((y, m)) = s.split_once('-') else {
        return false;
    };
    all_digits(y, 4) && digit_range(m, 1, 12)
}

fn is_valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    matches!(parts.as_slice(), [y, m, d] if all_digits(y, 4) && digit_range(m, 1, 12) && digit_range(d, 1, 31))
}

fn is_valid_yearless_date(s: &str) -> bool {
    let s = s.strip_prefix("--").unwrap_or(s);
    let parts: Vec<&str> = s.split('-').collect();
    matches!(parts.as_slice(), [m, d] if digit_range(m, 1, 12) && digit_range(d, 1, 31))
}

fn is_valid_week(s: &str) -> bool {
    let Some((y, w)) = s.split_once("-W") else {
        return false;
    };
    all_digits(y, 4) && digit_range(w, 1, 53)
}

fn valid_seconds(s: &str) -> bool {
    match s.split_once('.') {
        Some((whole, frac)) => {
            digit_range(whole, 0, 59)
                && !frac.is_empty()
                && frac.len() <= 3
                && frac.bytes().all(|b| b.is_ascii_digit())
        }
        None => digit_range(s, 0, 59),
    }
}

fn is_valid_time(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.as_slice() {
        [h, m] => digit_range(h, 0, 23) && digit_range(m, 0, 59),
        [h, m, sec] => digit_range(h, 0, 23) && digit_range(m, 0, 59) && valid_seconds(sec),
        _ => false,
    }
}

/// A full date, "T" or a single space, a time, and an optional "Z" or
/// numeric UTC offset (never both).
fn is_valid_global_datetime(s: &str) -> bool {
    if s.len() < 11 {
        return false;
    }
    let (date_part, rest) = s.split_at(10);
    if !is_valid_date(date_part) {
        return false;
    }
    if rest[0..1] != *"T" && rest[0..1] != *" " {
        return false;
    }
    let time_and_offset = &rest[1..];
    if time_and_offset.starts_with(' ') {
        return false;
    }
    if let Some(time_part) = time_and_offset.strip_suffix('Z') {
        return is_valid_time(time_part);
    }
    if time_and_offset.len() >= 6 {
        let (maybe_time, off) = time_and_offset.split_at(time_and_offset.len() - 6);
        if (off.starts_with('+') || off.starts_with('-'))
            && &off[3..4] == ":"
            && digit_range(&off[1..3], 0, 23)
            && digit_range(&off[4..6], 0, 59)
        {
            return is_valid_time(maybe_time);
        }
    }
    if time_and_offset.len() >= 5 {
        let (maybe_time, off) = time_and_offset.split_at(time_and_offset.len() - 5);
        if (off.starts_with('+') || off.starts_with('-'))
            && digit_range(&off[1..3], 0, 23)
            && digit_range(&off[3..5], 0, 59)
        {
            return is_valid_time(maybe_time);
        }
    }
    is_valid_time(time_and_offset)
}

fn is_valid_duration(s: &str) -> bool {
    match s.strip_prefix('P') {
        Some(rest) => is_valid_p_duration(rest),
        None => is_valid_flat_duration(s),
    }
}

/// Consumes leading `<digits><unit>` runs from `cursor` in the given unit
/// order, returning `None` if any unit's preceding digit-run isn't purely
/// digits (which also naturally rejects out-of-order units, since a unit
/// letter appearing "too early" ends up embedded inside a supposedly
/// all-digit span for a later unit).
fn consume_units<'a>(mut cursor: &'a str, units: &[char], any: &mut bool) -> Option<&'a str> {
    for unit in units {
        if let Some(idx) = cursor.find(*unit) {
            let num = &cursor[..idx];
            if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *any = true;
            cursor = &cursor[idx + 1..];
        }
    }
    Some(cursor)
}

fn is_valid_p_duration(rest: &str) -> bool {
    let (date_part, time_part) = match rest.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    let mut any = false;
    let Some(leftover) = consume_units(date_part, &['Y', 'M', 'D'], &mut any) else {
        return false;
    };
    if !leftover.is_empty() {
        return false;
    }
    if let Some(t) = time_part {
        if t.is_empty() {
            return false;
        }
        let mut any_time = false;
        let Some(leftover) = consume_units(t, &['H', 'M'], &mut any_time) else {
            return false;
        };
        let leftover = match leftover.strip_suffix('S') {
            Some(rest_s) if !rest_s.is_empty() => {
                let ok = match rest_s.split_once('.') {
                    Some((whole, frac)) => {
                        !whole.is_empty()
                            && whole.bytes().all(|b| b.is_ascii_digit())
                            && !frac.is_empty()
                            && frac.len() <= 3
                            && frac.bytes().all(|b| b.is_ascii_digit())
                    }
                    None => rest_s.bytes().all(|b| b.is_ascii_digit()),
                };
                if !ok {
                    return false;
                }
                any_time = true;
                ""
            }
            _ => leftover,
        };
        if !leftover.is_empty() || !any_time {
            return false;
        }
        any = true;
    }
    any
}

fn is_valid_duration_component(token: &str) -> bool {
    let Some(unit) = token.chars().next_back() else {
        return false;
    };
    if !matches!(unit, 'Y' | 'M' | 'W' | 'D' | 'H' | 'S') {
        return false;
    }
    let num = &token[..token.len() - unit.len_utf8()];
    match num.split_once('.') {
        Some((whole, frac)) => {
            !whole.is_empty()
                && whole.bytes().all(|b| b.is_ascii_digit())
                && !frac.is_empty()
                && frac.len() <= 3
                && frac.bytes().all(|b| b.is_ascii_digit())
        }
        None => !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn is_valid_flat_duration(s: &str) -> bool {
    let mut any = false;
    for token in s.xml_tokens() {
        if !is_valid_duration_component(token) {
            return false;
        }
        any = true;
    }
    any
}

const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

/// Whether `n` is an XHTML element that a `<label for>` may target.
fn is_labelable(n: roxmltree::Node) -> bool {
    if n.tag_name().namespace() != Some(XHTML_NS) {
        return false;
    }
    match n.tag_name().name() {
        "button" | "meter" | "output" | "progress" | "select" | "textarea" => true,
        "input" => n.attr_no_ns("type") != Some("hidden"),
        _ => false,
    }
}

fn push_idref(
    report: &mut Report,
    path: &str,
    node: roxmltree::Node,
    attr: &str,
    id: &str,
    why: &str,
) {
    report.push_node(
        RSC_005,
        Severity::Error,
        format!("the \"{attr}\" attribute refers to \"{id}\", {why}"),
        path.to_string(),
        node,
        "opf.content_document.idref_unresolved",
        vec![attr.to_string(), id.to_string()],
    );
}

/// One finding for an **IDREFS** attribute, however many of its tokens fail.
///
/// epubcheck's `idrefs-any` abstract pattern asserts
/// `every $idref in tokenize(...) satisfies ...` from a rule contexted on the
/// *element*, so a `headers="th1 th2"` naming two absent cells is one finding
/// there and was two here. Six attributes are declared through that pattern
/// (`aria-describedby`, `aria-labelledby`, `aria-controls`, `aria-flowto`,
/// `aria-owns`, `output/@for`) and `@headers` has its own rule of the same
/// shape — so this is a class of seven, of which
/// `schematron-error.xhtml` happens to exercise only the last.
///
/// Every failing token is still named, which epubcheck's message does not do:
/// matching its *count* is parity, matching its vagueness would not be. All
/// of them go into `params` after the attribute name, so a consumer gets the
/// list without parsing the sentence.
fn push_idrefs(
    report: &mut Report,
    path: &str,
    node: roxmltree::Node,
    attr: &str,
    ids: &[&str],
    why_one: &str,
    why_many: &str,
) {
    let text = match ids {
        [] => return,
        [only] => format!("the \"{attr}\" attribute refers to \"{only}\", {why_one}"),
        _ => {
            let quoted: Vec<String> = ids.iter().map(|i| format!("\"{i}\"")).collect();
            format!(
                "the \"{attr}\" attribute refers to {}, {why_many}",
                quoted.join(", ")
            )
        }
    };
    let mut params = vec![attr.to_string()];
    params.extend(ids.iter().map(|i| (*i).to_string()));
    report.push_node(
        RSC_005,
        Severity::Error,
        text,
        path.to_string(),
        node,
        "opf.content_document.idref_unresolved",
        params,
    );
}

/// HTML 4.5.10, what the base of a `ruby` may hold: "Phrasing content, but with
/// no ruby elements and with no ruby element descendants", or "a single ruby
/// element that itself has no ruby element descendants". An `rt` may hold any
/// phrasing content, a `ruby` too. One finding per base, at its first `ruby`.
/// The grammar answers for the sequence of bases and annotations; epubcheck
/// 5.4.0 checks that and not this.
pub(crate) fn check_ruby_bases(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    let is = |n: &roxmltree::Node, name: &str| {
        n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(XHTML_NS)
    };
    for ruby in doc.descendants().filter(|n| is(n, "ruby")) {
        let children: Vec<_> = ruby.children().collect();
        for base in children.split(|n| is(n, "rt") || is(n, "rp")) {
            let Some(inner) = base
                .iter()
                .flat_map(|n| n.descendants())
                .find(|n| is(n, "ruby"))
            else {
                continue;
            };
            let alone = inner.parent() == Some(ruby)
                && base.iter().all(|n| {
                    *n == inner
                        || n.is_comment()
                        || n.is_pi()
                        || n.text()
                            .is_some_and(|t| n.is_text() && crate::xmlext::is_xml_blank(t))
                });
            if alone && !inner.descendants().skip(1).any(|n| is(&n, "ruby")) {
                continue;
            }
            report.push_node(
                RSC_005,
                Severity::Error,
                "a \"ruby\" inside the base text of another must be the whole base and hold no \"ruby\" itself",
                path.to_string(),
                inner,
                "htm.ruby.nested_in_base",
                Vec::new(),
            );
        }
    }
}

fn is_html(n: &roxmltree::Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(XHTML_NS)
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
pub(crate) fn check_selects(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    for select in doc.descendants().filter(|n| is_html(n, "select")) {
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
                            .filter(|n| {
                                n.is_text() && !n.ancestors().any(|a| is_html(&a, "script"))
                            })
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
}

/// EPUB 3: HTML's `datalist` holds "either: phrasing content" or "zero or more
/// option and script-supporting elements", and the grammar, like epubcheck's,
/// takes the two mixed. Reported once, at the first child that does not belong
/// beside an `option`.
pub(crate) fn check_datalists(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    for list in doc.descendants().filter(|n| is_html(n, "datalist")) {
        if !list.children().any(|n| is_html(&n, "option")) {
            continue;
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
        let Some(stray) = stray else { continue };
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
}

/// EPUB 2: the names in a cell's `headers` that are the id of no element in
/// the document. Any element will do, where HTML wants a `th` of the same
/// table: XML's IDREF only asks that the ID exist. A token that is not a name
/// is skipped, being the grammar's finding.
pub(crate) fn check_epub2_headers(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    let mut ids: Option<std::collections::HashSet<&str>> = None;
    for cell in doc.descendants().filter(|n| {
        n.tag_name().namespace() == Some(XHTML_NS) && matches!(n.tag_name().name(), "td" | "th")
    }) {
        let Some(headers) = cell.attr_no_ns("headers") else {
            continue;
        };
        let ids = ids.get_or_insert_with(|| {
            doc.descendants()
                .filter_map(|n| n.attr_no_ns("id"))
                .map(crate::xmlext::trim_xml_space)
                .collect()
        });
        let bad: Vec<&str> = headers
            .xml_tokens()
            .filter(|t| crate::xmlname::is_ncname(t) && !ids.contains(t))
            .collect();
        push_idrefs(
            report,
            path,
            cell,
            "headers",
            &bad,
            "which is not the id of any element in this document",
            "which are not the ids of any elements in this document",
        );
    }
}

/// EPUB 3 (XHTML5) IDREF/IDREFS resolution: every id referenced by an ARIA
/// relationship, `@form`, `@list`, `label/@for`, `@headers`,
/// `@aria-activedescendant`, or a MathML `@xref`/`@indenttarget` must resolve
/// to an element in the same document — and, where the reference is typed, to
/// the right kind of element. epubcheck enforces these in its XHTML Schematron
/// and reports RSC-005; done here in Rust because checking each
/// whitespace-separated token needs iteration the XPath 1.0 core lacks.
///
/// **This is the only implementation of the rule** (#76). A second one lived
/// in `opf`'s content-document loop and covered the same ground more thinly -
/// existence only, with none of the type constraints - so in EPUB 3 a single
/// dangling reference produced two RSC-005 where epubcheck produces one. It
/// was deleted rather than merged: every attribute it named is handled here,
/// except `aria-details`, which is a false positive. Probed one book each,
/// counting RSC-005: a dangling `aria-details` draws **nothing** from
/// epubcheck, while `@form`, `@list`, `label/@for` and `@headers` each draw
/// exactly one, all of them from this function.
///
/// Known under-report, deliberately left: an element carrying
/// `@aria-activedescendant` must also declare `@role`, which epubcheck
/// enforces in its grammar. That is a schema rule, not an ID-reference one,
/// and is not implemented here or in the RNG.
pub(crate) fn check_idref_resolution(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    // id -> owning element (first wins; a duplicate id is a separate error).
    let mut id_owner: std::collections::HashMap<&str, roxmltree::Node> =
        std::collections::HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attr_no_ns("id") {
            id_owner.entry(id).or_insert(n);
        }
    }
    let no_such = "which is not the id of any element in the document";
    let no_such_many = "which are not ids of any element in the document";

    for n in doc.descendants().filter(|n| n.is_element()) {
        let is_html = n.tag_name().namespace() == Some(XHTML_NS);
        let local = n.tag_name().name();

        // ARIA relationship IDREFS (on any element): every token must resolve.
        for attr in [
            "aria-describedby",
            "aria-labelledby",
            "aria-controls",
            "aria-flowto",
            "aria-owns",
        ] {
            if let Some(v) = n.attr_no_ns(attr) {
                let bad: Vec<&str> = v
                    .xml_tokens()
                    .filter(|tok| !id_owner.contains_key(tok))
                    .collect();
                push_idrefs(report, path, n, attr, &bad, no_such, no_such_many);
            }
        }

        // @aria-activedescendant: a single id that must be a *descendant*.
        if let Some(id) = n.attr_no_ns("aria-activedescendant") {
            let is_descendant = n
                .descendants()
                .skip(1)
                .any(|d| d.is_element() && d.attr_no_ns("id") == Some(id));
            if !is_descendant {
                push_idref(
                    report,
                    path,
                    n,
                    "aria-activedescendant",
                    id,
                    "which is not a descendant element",
                );
            }
        }

        if is_html {
            // @form -> a "form" element.
            if let Some(id) = n.attr_no_ns("form") {
                let ok = id_owner.get(id).is_some_and(|t| {
                    t.tag_name().name() == "form" && t.tag_name().namespace() == Some(XHTML_NS)
                });
                if !ok {
                    push_idref(
                        report,
                        path,
                        n,
                        "form",
                        id,
                        "which is not a \"form\" element",
                    );
                }
            }
            // input/@list -> a "datalist" element.
            if local == "input"
                && let Some(id) = n.attr_no_ns("list")
            {
                let ok = id_owner.get(id).is_some_and(|t| {
                    t.tag_name().name() == "datalist" && t.tag_name().namespace() == Some(XHTML_NS)
                });
                if !ok {
                    push_idref(
                        report,
                        path,
                        n,
                        "list",
                        id,
                        "which is not a \"datalist\" element",
                    );
                }
            }
            // label/@for -> a labelable element; output/@for -> IDREFS to any.
            if let Some(v) = n.attr_no_ns("for") {
                if local == "label" {
                    match id_owner.get(v) {
                        None => push_idref(report, path, n, "for", v, no_such),
                        Some(t) if !is_labelable(*t) => push_idref(
                            report,
                            path,
                            n,
                            "for",
                            v,
                            "which is not a labelable element",
                        ),
                        Some(_) => {}
                    }
                } else if local == "output" {
                    let bad: Vec<&str> = v
                        .xml_tokens()
                        .filter(|tok| !id_owner.contains_key(tok))
                        .collect();
                    push_idrefs(report, path, n, "for", &bad, no_such, no_such_many);
                }
            }
            // @headers -> "th" cells in the same table.
            if let Some(v) = n.attr_no_ns("headers") {
                let table = n.ancestors().find(|a| {
                    a.is_element()
                        && a.tag_name().name() == "table"
                        && a.tag_name().namespace() == Some(XHTML_NS)
                });
                let bad: Vec<&str> = v
                    .xml_tokens()
                    .filter(|tok| {
                        !table.is_some_and(|t| {
                            t.descendants().any(|d| {
                                d.tag_name().name() == "th"
                                    && d.tag_name().namespace() == Some(XHTML_NS)
                                    && d.attr_no_ns("id") == Some(*tok)
                            })
                        })
                    })
                    .collect();
                push_idrefs(
                    report,
                    path,
                    n,
                    "headers",
                    &bad,
                    "which is not a \"th\" cell in the same table",
                    "which are not \"th\" cells in the same table",
                );
            }
        }

        // MathML @xref / @indenttarget -> any element.
        if n.tag_name().namespace() == Some(MATHML_NS) {
            for attr in ["xref", "indenttarget"] {
                if let Some(id) = n.attr_no_ns(attr)
                    && !id_owner.contains_key(id)
                {
                    push_idref(report, path, n, attr, id, no_such);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {

    /// `doctype_ids` reads the two identifiers, in every spelling XML allows.
    #[test]
    fn doctype_identifiers_are_read() {
        fn ids(t: &str) -> (Option<String>, Option<&str>) {
            super::doctype_ids(t)
        }
        assert_eq!(
            ids(r#"<!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://x/ncx.dtd">"#),
            (
                Some("-//NISO//DTD ncx 2005-1//EN".to_string()),
                Some("http://x/ncx.dtd")
            )
        );
        assert_eq!(
            ids(r#"<!DOCTYPE ncx SYSTEM "http://x/ncx.dtd">"#),
            (None, Some("http://x/ncx.dtd"))
        );
        assert_eq!(ids("<!DOCTYPE ncx>"), (None, None));
        assert_eq!(ids("<html/>"), (None, None));
        assert_eq!(
            ids("<!DOCTYPE p PUBLIC 'pub' 'sys'>"),
            (Some("pub".to_string()), Some("sys"))
        );
        assert_eq!(
            ids(r#"<!DOCTYPE p PUBLIC "pub">"#),
            (Some("pub".to_string()), None)
        );
        // An internal subset may hold quotes of its own; they are not ids.
        assert_eq!(ids(r#"<!DOCTYPE p [<!ENTITY x "y">]>"#), (None, None));
    }

    /// The NCX takes the NCX 2005-1 DOCTYPE or none at all.
    ///
    /// Measured against epubcheck 5.3.0, one book per spelling. The shelf
    /// cannot protect it: of its 463 NCX files, 263 carry no doctype and the
    /// other 200 carry exactly this pair - **none carries a third thing.**
    #[test]
    fn the_ncx_takes_its_own_doctype_or_none() {
        let fires = |doctype: &str| -> usize {
            let text = format!(
                "<?xml version=\"1.0\"?>\n{doctype}\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"/>"
            );
            let mut r = crate::report::Report::default();
            super::check_ncx_doctype(&text, "toc.ncx", &mut r);
            r.messages.len()
        };
        assert_eq!(
            fires(
                r#"<!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd">"#
            ),
            0
        );
        assert_eq!(fires(""), 0, "no doctype says nothing");
        for bad in [
            r#"<!DOCTYPE ncx PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">"#,
            r#"<!DOCTYPE ncx SYSTEM "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd">"#,
            "<!DOCTYPE ncx>",
        ] {
            assert_eq!(fires(bad), 1, "{bad}");
        }
    }

    /// A package document's DOCTYPE is judged only when it declares an
    /// identifier - and the missing gate was a false positive of ours.
    ///
    /// `DeclarationHandler`:76 enters the check on `publicId != null ||
    /// systemId != null`, so a bare `<!DOCTYPE html>` on a package document is
    /// silent in epubcheck and used to draw HTM-009 here. Measured, one book
    /// per spelling. Population on the shelf is zero in both directions: all
    /// 474 package documents carry no doctype at all.
    #[test]
    fn a_package_doctype_is_judged_only_when_it_names_a_dtd() {
        let fires = |doctype: &str| -> usize {
            let text = format!(
                "<?xml version=\"1.0\"?>\n{doctype}\n<package xmlns=\"http://www.idpf.org/2007/opf\"/>"
            );
            let mut r = crate::report::Report::default();
            super::check_opf_doctype(&text, "package.opf", &mut r);
            r.messages.len()
        };
        assert_eq!(fires(""), 0, "no doctype");
        assert_eq!(fires("<!DOCTYPE package>"), 0, "no identifier to judge");
        assert_eq!(fires("<!DOCTYPE html>"), 0, "no identifier to judge");
        assert_eq!(
            fires(
                r#"<!DOCTYPE package PUBLIC "+//ISBN 0-9673008-1-9//DTD OEB 1.2 Package//EN" "http://openebook.org/dtds/oeb-1.2/oebpkg12.dtd">"#
            ),
            0,
            "the one legacy spelling"
        );
        assert_eq!(
            fires(
                r#"<!DOCTYPE package PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">"#
            ),
            1,
            "the right root with somebody else's DTD"
        );
    }
    use super::*;

    fn run_raw(text: &str) -> Vec<&'static str> {
        let mut report = Report::new();
        check_raw(
            text,
            "content.xhtml",
            "application/xhtml+xml",
            true,
            &mut report,
        );
        report.messages.iter().map(|m| m.id).collect()
    }

    fn run_dom(xhtml: &str) -> Vec<&'static str> {
        let d = crate::ocf::parse_xml(xhtml).unwrap();
        let mut report = Report::new();
        check_dom(&d, "content.xhtml", true, &mut report);
        report.messages.iter().map(|m| m.id).collect()
    }

    /// EPUB 2 DOM checks all share the `RSC-005` id, so tests key off the
    /// finer `rule` sub-code.
    fn run_dom_epub2(xhtml: &str) -> Vec<&'static str> {
        let d = crate::ocf::parse_xml(xhtml).unwrap();
        let mut report = Report::new();
        check_dom_epub2(&d, "content.xhtml", &mut report);
        report.messages.iter().filter_map(|m| m.rule).collect()
    }

    /// Run IDREF/IDREFS resolution over a `<body>` snippet; return the message
    /// texts of the RSC-005 findings.
    fn idref_findings(body: &str) -> Vec<String> {
        let xml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#
        );
        let d = crate::ocf::parse_xml(&xml).unwrap();
        let mut report = Report::new();
        check_idref_resolution(&d, "c.xhtml", &mut report);
        report.messages.into_iter().map(|m| m.text).collect()
    }

    /// `<input type="image">` needs a non-empty `alt` (#109).
    ///
    /// Noticed while probing #107's `input@src` and left open then, because a
    /// conditional-on-attribute-value requirement is the kind that invents
    /// false positives when guessed. The boundary was probed instead, one book
    /// per shape against 5.3.0, and it is small: the requirement turns on
    /// `type="image"` alone, `src` is not required, and every other `type` is
    /// unaffected.
    ///
    /// Checked here rather than in the grammar on purpose. epubcheck splits
    /// `<input>` into one element definition per `type`, so the rule falls out
    /// of `input.image.attrs`; reproducing that split to reach one rule is a
    /// large change, and our RELAX NG engine reports a missing required
    /// attribute *without naming it* — where naming it is the whole diagnosis.
    ///
    /// The shelf cannot see any of this: **0 of its 405 books contain an
    /// `<input type="image">` at all**, so the probes are the evidence and the
    /// unchanged per-book diff is not.
    #[test]
    fn an_image_input_needs_a_non_empty_alt() {
        let ids = |input: &str| -> Vec<&'static str> {
            let xhtml = format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head>
<body><form action="x">{input}</form></body></html>"#
            );
            let d = roxmltree::Document::parse(&xhtml).unwrap();
            let mut report = Report::default();
            check_dom(&d, "c.xhtml", true, &mut report);
            report.messages.iter().map(|m| m.id).collect()
        };

        assert_eq!(
            ids(r#"<input type="image" src="i.png"/>"#),
            vec![RSC_005],
            "no alt at all"
        );
        assert_eq!(
            ids(r#"<input type="image" src="i.png" alt=""/>"#),
            vec![RSC_005],
            "an empty alt is invalid, not absent - epubcheck words these differently"
        );
        assert!(
            ids(r#"<input type="image" src="i.png" alt="a"/>"#).is_empty(),
            "the ordinary case"
        );
        assert!(
            ids(r#"<input type="image" alt="a"/>"#).is_empty(),
            "src is not required - probed, not assumed"
        );
        assert!(ids(r#"<input type="text"/>"#).is_empty(), "another type");
        assert!(ids("<input/>").is_empty(), "no type at all");
    }

    #[test]
    fn idref_broken_aria_flagged_valid_clean() {
        let f = idref_findings(r#"<p aria-describedby="miss">x</p>"#);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(
            f[0].contains("aria-describedby") && f[0].contains("miss"),
            "{f:?}"
        );
        assert!(idref_findings(r#"<p id="d">d</p><p aria-describedby="d">x</p>"#).is_empty());
    }

    #[test]
    fn idref_multi_token_flags_only_the_missing_one() {
        let f = idref_findings(r#"<p id="ok">a</p><p aria-labelledby="ok miss">x</p>"#);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].contains("miss"), "{f:?}");
    }

    #[test]
    fn idref_typed_form_needs_a_form_target() {
        assert_eq!(
            idref_findings(r#"<div id="x">a</div><input form="x"/>"#).len(),
            1
        );
        assert!(idref_findings(r#"<form id="f"><input form="f"/></form>"#).is_empty());
    }

    #[test]
    fn idref_label_for_needs_a_labelable_target() {
        assert_eq!(
            idref_findings(r#"<p id="p">a</p><label for="p">x</label>"#).len(),
            1
        );
        assert!(idref_findings(r#"<input id="i"/><label for="i">x</label>"#).is_empty());
    }

    #[test]
    fn idref_aria_activedescendant_must_be_a_descendant() {
        assert_eq!(
            idref_findings(r#"<p id="o">o</p><div aria-activedescendant="o">x</div>"#).len(),
            1
        );
        assert!(
            idref_findings(r#"<div aria-activedescendant="c"><span id="c">x</span></div>"#)
                .is_empty()
        );
    }

    #[test]
    fn idref_headers_must_be_th_in_the_same_table() {
        assert_eq!(
            idref_findings(r#"<table><tr><td id="c">h</td><td headers="c">x</td></tr></table>"#)
                .len(),
            1
        );
        assert!(
            idref_findings(r#"<table><tr><th id="c">h</th><td headers="c">x</td></tr></table>"#)
                .is_empty()
        );
    }

    /// The HTML5-only element check used to live here *as well as* in the
    /// EPUB 2 RELAX NG grammar, so every `<section>`/`<figure>` in an EPUB 2
    /// book produced two findings at the same line:col with two different
    /// wordings. Found on a real book with 47 `<figure>`s — 94 errors.
    ///
    /// The same double report had already been fixed once, for bare text in
    /// `<body>` (Doitsu, MobileRead #100); the element list was left behind.
    /// The grammar rejects all 26 of them, in both block and inline position,
    /// so this check is gone and `check_dom_epub2` keeps only what the
    /// grammar cannot express.
    /// An XHTML 1.0 doctype declares the HTML named entities just as 1.1
    /// does — epubcheck bundles `xhtml1-strict.dtd` and
    /// `xhtml1-transitional.dtd` for exactly that — so `&nbsp;` in such a
    /// document is not undeclared.
    ///
    /// Conflating "is this the doctype EPUB 2 wants" with "does this DTD
    /// declare the entities" cost more than a wrong message: the document
    /// then failed to parse, so it was dropped from every DOM check. One real
    /// book had 15 fatals and one other finding on a file whose siblings each
    /// produced ~300. The HTM-004 half must stay strict, which is the second
    /// assertion here.
    #[test]
    fn xhtml_1_0_doctype_declares_the_named_entities() {
        let doc = |public_id: &str| {
            format!(
                "<!DOCTYPE html PUBLIC \"{public_id}\" \"x.dtd\">\
                 <html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\
                 <p>a&nbsp;b</p></body></html>"
            )
        };
        let rules = |text: &str| {
            let mut r = Report::new();
            check_raw(text, "c.xhtml", "application/xhtml+xml", false, &mut r);
            r.messages.iter().filter_map(|m| m.rule).collect::<Vec<_>>()
        };
        for id in [
            "-//W3C//DTD XHTML 1.1//EN",
            "-//W3C//DTD XHTML 1.0 Strict//EN",
            "-//W3C//DTD XHTML 1.0 Transitional//EN",
        ] {
            assert!(
                !rules(&doc(id)).contains(&"htm.entity.undeclared"),
                "{id} declares &nbsp;"
            );
        }
        // Still HTM-004 for anything that is not the 1.1/OEB pair, because
        // epubcheck compares that identifier exactly.
        assert!(
            rules(&doc("-//W3C//DTD XHTML 1.0 Strict//EN"))
                .contains(&"htm.doctype.epub2_unrecognized_public_id"),
            "an XHTML 1.0 doctype is still the wrong one for EPUB 2"
        );
        // A doctype that declares nothing still leaves &nbsp; undeclared.
        assert!(
            rules(&doc("-//W3C//DTD HTML 4.01//EN")).contains(&"htm.entity.undeclared"),
            "an unbundled DTD cannot be assumed to declare the entities"
        );
    }

    #[test]
    fn a_select_follows_its_display_size_and_a_datalist_is_not_mixed() {
        let rules = |body: &str| {
            let text = format!("<p xmlns=\"http://www.w3.org/1999/xhtml\">{body}</p>");
            let doc = roxmltree::Document::parse(&text).unwrap();
            let mut r = Report::new();
            super::check_selects(&doc, "c.xhtml", &mut r);
            super::check_datalists(&doc, "c.xhtml", &mut r);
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

    #[test]
    fn a_ruby_base_holds_no_ruby_or_one_alone() {
        let count = |ruby: &str| {
            let text = format!("<p xmlns=\"http://www.w3.org/1999/xhtml\">{ruby}</p>");
            let doc = roxmltree::Document::parse(&text).unwrap();
            let mut r = Report::new();
            super::check_ruby_bases(&doc, "c.xhtml", &mut r);
            r.messages.len()
        };
        for ok in [
            "<ruby>a<rt>b</rt></ruby>",
            "<ruby><ruby>a<rt>b</rt></ruby><rt>c</rt></ruby>",
            "<ruby>\n <ruby>a<rt>b</rt></ruby>\n <!-- c --><rt>c</rt></ruby>",
            "<ruby>a<rt><ruby>b<rt>c</rt></ruby></rt></ruby>",
            "<ruby>x<rt>y</rt><ruby>a<rt>b</rt></ruby><rt>c</rt></ruby>",
        ] {
            assert_eq!(count(ok), 0, "{ok}");
        }
        for bad in [
            "<ruby>x<ruby>a<rt>b</rt></ruby><rt>c</rt></ruby>",
            "<ruby><span><ruby>a<rt>b</rt></ruby></span><rt>c</rt></ruby>",
            "<ruby><ruby>a<rt>b</rt></ruby><ruby>a<rt>b</rt></ruby><rt>c</rt></ruby>",
            "<ruby><ruby>a<rt><ruby>b<rt>c</rt></ruby></rt></ruby><rt>c</rt></ruby>",
        ] {
            assert_eq!(count(bad), 1, "{bad}");
        }
    }

    /// XML 1.0 § 4.2.2 normalizes a public identifier's white space before
    /// any match, and OPS 2.0.1's XHTML rule is about one media type.
    #[test]
    fn the_epub_2_doctype_rule_normalizes_the_public_id_and_asks_one_media_type() {
        let fires = |public_id: &str, mt: &str| {
            let text = format!(
                "<!DOCTYPE html PUBLIC \"{public_id}\" \"x.dtd\">\
                 <html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>a&nbsp;b</p></body></html>"
            );
            let mut r = Report::new();
            check_raw(&text, "c.xhtml", mt, false, &mut r);
            let rules: Vec<_> = r.messages.iter().filter_map(|m| m.rule).collect();
            rules.contains(&"htm.doctype.epub2_unrecognized_public_id")
                || rules.contains(&"htm.entity.undeclared")
        };
        const XHTML: &str = "application/xhtml+xml";
        for id in [
            "-//W3C//DTD XHTML 1.1//EN",
            "-//W3C//DTD  XHTML 1.1//EN",
            "-//W3C//DTD XHTML\n  1.1//EN",
            " -//W3C//DTD XHTML 1.1//EN ",
        ] {
            assert!(!fires(id, XHTML), "{id:?}");
        }
        assert!(fires("-//W3C//DTD XHTML1.1//EN", XHTML));
        assert!(fires("-//w3c//dtd xhtml 1.1//en", XHTML));
        const STRICT: &str = "-//W3C//DTD XHTML 1.0 Strict//EN";
        assert!(fires(STRICT, XHTML));
        assert!(!fires(STRICT, "text/html"));
        assert!(!fires(STRICT, "text/x-oeb1-document"));
    }

    /// EPUB 3.3 § 3.9 allows an XHTML document no external identifier, so a
    /// `SYSTEM` one is HTM-004 as a `PUBLIC` one is, however it is spaced.
    #[test]
    fn an_epub_3_doctype_has_no_external_identifier() {
        let rules = |doctype: &str| {
            let text = format!("{doctype}<html xmlns=\"http://www.w3.org/1999/xhtml\"/>");
            let mut r = Report::new();
            check_raw(&text, "c.xhtml", "application/xhtml+xml", true, &mut r);
            r.messages.iter().filter_map(|m| m.rule).collect::<Vec<_>>()
        };
        assert!(rules("<!DOCTYPE html>").is_empty());
        assert!(rules("<!DOCTYPE html SYSTEM 'about:legacy-compat'>").is_empty());
        assert_eq!(
            rules("<!DOCTYPE html SYSTEM \"xhtml11.dtd\">"),
            ["htm.doctype.epub3_system_id"]
        );
        assert_eq!(
            rules("<!DOCTYPE html\nPUBLIC\n\"-//W3C//DTD XHTML 1.1//EN\" \"x.dtd\">"),
            ["htm.doctype.epub3_obsolete_public_id"]
        );
    }

    /// A bare `&` is the commonest XML error in a hand-edited ebook, and it
    /// used to fall between two checks: the parse-failure path suppresses
    /// entity errors on the grounds that this scan owns them, and this scan
    /// walked straight past a `&` with no name after it. The document then
    /// failed to parse and *every* DOM check on it was silently skipped, so
    /// the book validated clean — Doitsu, MobileRead #126.
    #[test]
    fn a_bare_ampersand_is_reported() {
        let rules = |body: &str| {
            let mut r = Report::new();
            let text =
                format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>{body}</body></html>");
            check_raw(&text, "c.xhtml", "application/xhtml+xml", true, &mut r);
            r.messages.iter().filter_map(|m| m.rule).collect::<Vec<_>>()
        };
        assert!(rules("<p>Tom & Jerry</p>").contains(&"htm.entity.bare_ampersand"));
        // Everything that is a real reference must stay silent.
        for ok in [
            "<p>A &amp; B</p>",
            "<p>&#39;</p>",
            "<p>&#x27;</p>",
            "<p>&lt;tag&gt;</p>",
            "<!-- a & in a comment -->",
        ] {
            assert!(
                !rules(ok).contains(&"htm.entity.bare_ampersand"),
                "must stay silent: {ok}"
            );
        }
    }

    #[test]
    fn epub2_dom_no_longer_duplicates_the_grammars_element_check() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><section>x</section></body></html>"#;
        assert!(
            run_dom_epub2(doc).is_empty(),
            "the grammar reports HTML5-only elements; this must not report them too"
        );
    }

    #[test]
    fn xml_11_declaration_errors() {
        assert_eq!(run_raw("<?xml version=\"1.1\"?><html/>"), vec![HTM_001]);
        assert!(run_raw("<?xml version=\"1.0\"?><html/>").is_empty());
    }

    #[test]
    fn obsolete_public_doctype_errors() {
        let text = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd"><html/>"#;
        assert_eq!(run_raw(text), vec![HTM_004]);
    }

    #[test]
    fn legacy_compat_doctype_is_valid() {
        let text = r#"<!DOCTYPE html SYSTEM "about:legacy-compat"><html/>"#;
        assert!(run_raw(text).is_empty());
    }

    #[test]
    fn epub2_xhtml11_dtd_doctype_is_not_flagged() {
        // A real false positive found via the corpus, not by inspection:
        // dozens of EPUB2 fixtures across the corpus legitimately use this
        // exact doctype as their standard XHTML 1.1 content-document
        // template - HTM-004 only applies to EPUB3's stricter content
        // model.
        let text = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd"><html/>"#;
        let mut report = Report::new();
        check_raw(
            text,
            "content.xhtml",
            "application/xhtml+xml",
            false,
            &mut report,
        );
        assert!(report.messages.is_empty());
    }

    #[test]
    fn external_entity_errors() {
        let text = "<!DOCTYPE html [\n  <!ENTITY foo SYSTEM \"sample.dtd\">\n]><html/>";
        assert_eq!(run_raw(text), vec![HTM_003]);
    }

    #[test]
    fn internal_only_entity_is_valid() {
        let text = "<!DOCTYPE html [\n  <!ENTITY foo \"foo\">\n]><html/>";
        assert!(run_raw(text).is_empty());
    }

    #[test]
    fn reserved_namespace_attribute_errors() {
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:w3="http://example.w3.org" xmlns:idpf="http://example.idpf.org" xmlns:ok="http://example.org/w3.org">
            <body w3:attr="disallowed" idpf:attr="disallowed" ok:attr="allowed"/>
        </html>"#;
        let ids = run_dom(xhtml);
        assert_eq!(ids, vec![HTM_054, HTM_054]);
    }

    #[test]
    fn known_epub_and_xhtml_namespaces_are_not_reserved() {
        // epub:type is a legitimate, standard attribute - not a custom
        // attribute impersonating a w3.org/idpf.org affiliation. A real
        // false positive found via a real nav fixture
        // (epub:type="toc"), not by inspection.
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
            <body><nav epub:type="toc"/></body>
        </html>"#;
        assert!(run_dom(xhtml).is_empty());
    }

    #[test]
    fn discouraged_elements() {
        for el in ["base", "embed", "rp"] {
            let xhtml = format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><{el}/></body></html>"#
            );
            assert_eq!(run_dom(&xhtml), vec![HTM_055], "element {el}");
        }
    }

    #[test]
    fn ssml_ph_empty_errors() {
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ssml="http://www.w3.org/2001/10/synthesis">
            <body><span ssml:ph=" "></span><span ssml:ph="ok"></span></body>
        </html>"#;
        assert_eq!(run_dom(xhtml), vec![HTM_007]);
    }

    #[test]
    fn invalid_data_attrs() {
        let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
            <div data-=""/>
            <div data--test=""/>
            <div data-ERR=""/>
            <div data-ok=""/>
        </body></html>"#;
        assert_eq!(run_dom(xhtml), vec![HTM_061, HTM_061, HTM_061]);
    }

    #[test]
    fn data_attribute_name_shape() {
        // #35: name-shape-only, deliberately not re-validating the suffix
        // (a malformed one is HTM-061's job, see invalid_data_attrs above
        // and is_data_attribute_name's own doc comment).
        assert!(is_data_attribute_name("data-foo"));
        assert!(is_data_attribute_name("data-x-y-z"));
        assert!(is_data_attribute_name("data-ERR")); // shape matches; HTM-061 catches the case
        assert!(is_data_attribute_name("data-")); // shape matches; HTM-061 catches the emptiness
        assert!(!is_data_attribute_name("data"));
        assert!(!is_data_attribute_name("aria-label"));
        assert!(!is_data_attribute_name(""));
    }

    #[test]
    fn opf_doctype_errors() {
        let mut report = Report::new();
        check_opf_doctype(
            "<!DOCTYPE html PUBLIC \"x\" \"y\"><package/>",
            "content.opf",
            &mut report,
        );
        let ids: Vec<_> = report.messages.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![HTM_009]);

        let mut report = Report::new();
        check_opf_doctype("<package/>", "content.opf", &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn opf_doctype_with_matching_root_name_is_valid() {
        // A real false positive found via the corpus: the legacy OEB 1.2
        // *Package* doctype's root name ("package") matches the OPF's own
        // root element, so it's explicitly valid - only a root-name
        // mismatch (e.g. an "html" doctype in a "package" document) is an
        // actual error; the PUBLIC identifier itself isn't what's judged.
        let text = r#"<!DOCTYPE package PUBLIC "+//ISBN 0-9673008-1-9//DTD OEB 1.2 Package//EN" "http://openebook.org/dtds/oeb-1.2/oebpkg12.dtd"><package/>"#;
        let mut report = Report::new();
        check_opf_doctype(text, "content.opf", &mut report);
        assert!(report.messages.is_empty());
    }

    #[test]
    fn clean_document_no_findings() {
        let xhtml = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body data-ok="1"/></html>"#;
        assert!(run_raw(xhtml).is_empty());
        assert!(run_dom(xhtml).is_empty());
    }

    #[test]
    fn datetime_rejects_all_25_real_invalid_values() {
        // Every one of `time-error.xhtml`'s 25 real corpus datetime values,
        // each individually confirmed invalid.
        const INVALID: &[&str] = &[
            "201",
            "09999001",
            "01--31",
            "---12-31",
            "3123-05-31-12",
            "2019-01-25T 12:12:12Z",
            "2019-01-2512:12:12",
            "2019-01-25A12:12:12Z",
            "2019-01-25T12:12:12-0500Z",
            "2019-01-25 12:12:12-05 00",
            "2019-01-25 12:12:12.33777",
            "2018-W522",
            "2019W01",
            "08::40",
            "19:24:291",
            "14:08:59.999999",
            "P32DT",
            "P32D223T12H",
            "P23DT32M12H",
            "PT2.1112S",
            "PT12H9",
            "P12T431M",
            "9123W12",
            "  1231 23D  ",
            "343HD",
        ];
        for v in INVALID {
            assert!(!is_valid_html5_datetime(v), "expected invalid: {v}");
        }
    }

    #[test]
    fn datetime_accepts_all_real_valid_values() {
        // Every one of `time-valid.xhtml`'s real corpus datetime values.
        const VALID: &[&str] = &[
            "2019",
            "0001",
            "01-31",
            "02-28",
            "--12-31",
            "3123-05-31",
            "1200-08",
            "2019-01-25T12:12:12Z",
            "2019-01-25 12:12:12",
            "2019-01-25 12:12:12Z",
            "2019-01-25 12:12:12-0500",
            "2019-01-25 12:12:12-05:00",
            "2019-01-25 12:12:12.777",
            "2018-W52",
            "2019-W01",
            "08:40",
            "19:24:29",
            "14:08:59.999",
            "P32D",
            "P32DT12H",
            "P23DT12H32M1231S",
            "PT12H23M12.112S",
            "PT12H",
            "PT431M",
            "PT12.433S",
            "9123W",
            "  123123D  ",
            "343H",
            "1M",
            "12S",
            "12.12S",
            "123W 123H   32D 12S",
            "2014-03",
        ];
        for v in VALID {
            assert!(is_valid_html5_datetime(v), "expected valid: {v}");
        }
    }

    #[test]
    fn entity_missing_semicolon_and_unknown_name() {
        let mut report = Report::new();
        check_entities("&amp ", "content.xhtml", true, &mut report);
        assert_eq!(
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![RSC_016]
        );

        let mut report = Report::new();
        check_entities("&foo;", "content.xhtml", true, &mut report);
        assert_eq!(
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![RSC_016]
        );
    }

    #[test]
    fn entity_predefined_and_declared_are_valid() {
        let mut report = Report::new();
        check_entities("&amp; &lt; &gt;", "content.xhtml", true, &mut report);
        assert!(report.messages.is_empty());

        let mut report = Report::new();
        check_entities(
            "<!DOCTYPE html [<!ENTITY foo \"bar\">]><p>&foo;</p>",
            "content.xhtml",
            true,
            &mut report,
        );
        assert!(report.messages.is_empty());
    }

    #[test]
    fn epub2_xhtml_named_entities_are_valid() {
        // A recognized EPUB 2 XHTML DOCTYPE pulls in the external DTD that
        // declares `&nbsp;` & friends - they must not be flagged (forum
        // report: French ebooks, `<p>&nbsp;</p>` spacing).
        let doc = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" ",
            "\"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">",
            "<html><body><p>&nbsp;&eacute;&copy;&mdash;</p></body></html>"
        );
        let mut report = Report::new();
        check_entities(doc, "content.xhtml", false, &mut report);
        assert!(report.messages.is_empty(), "{:?}", report.messages);
    }

    #[test]
    fn epub3_named_entities_still_undeclared() {
        // EPUB 3 keeps the strict rule: `&nbsp;` without an internal
        // declaration is an undeclared-entity RSC-016 (must be numeric).
        let mut report = Report::new();
        check_entities(
            "<html><body><p>&nbsp;</p></body></html>",
            "c.xhtml",
            true,
            &mut report,
        );
        assert_eq!(
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![RSC_016]
        );
    }

    #[test]
    fn epub2_named_entity_without_known_doctype_still_flagged() {
        // EPUB 2 but no recognized XHTML DOCTYPE => the external DTD isn't
        // pulled in, so the entity is genuinely undeclared (matches the
        // HTM-004 the DOCTYPE check separately raises).
        let mut report = Report::new();
        check_entities(
            "<html><body><p>&nbsp;</p></body></html>",
            "c.xhtml",
            false,
            &mut report,
        );
        assert_eq!(
            report.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![RSC_016]
        );
    }

    /// The exact shape from issue #23: an XHTML 1.1 DOCTYPE plus `&nbsp;`,
    /// which is what Sigil writes by default. It must parse, and the id
    /// must be visible to the id-based checks.
    #[test]
    fn declare_dtd_entities_makes_the_epub2_nbsp_shape_parse() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\n",
            "<h1 id=\"sigil_toc_id_3\">a&nbsp;b</h1>\n",
            "</body></html>",
        );
        assert!(
            crate::ocf::parse_xml(text).is_err(),
            "precondition: the raw document is what roxmltree cannot parse"
        );
        let (out, _) = declare_dtd_entities(text.to_string(), false);
        let doc = crate::ocf::parse_xml(&out).expect("declared entities should let it parse");
        let h1 = doc.descendants().find(|n| n.has_tag_name("h1")).unwrap();
        assert_eq!(h1.attribute("id"), Some("sigil_toc_id_3"));
        assert_eq!(h1.text(), Some("a\u{a0}b"));
    }

    /// Issue #25. A `[1]` footnote marker in the body - one of the most
    /// ordinary things in a real book - used to make `extract_doctype`
    /// search the whole rest of the document for an internal subset, decide
    /// the footnote's bracket was one, and inject the entity declarations
    /// into the middle of the body. 78 false fatals across 11 books, on
    /// documents that are perfectly valid.
    #[test]
    fn declare_dtd_entities_is_not_confused_by_brackets_in_the_body() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\n",
            "<p>A footnote marker [1] in the body.</p>\n",
            "<p>a&nbsp;b</p>\n",
            "</body></html>",
        );
        let (out, _) = declare_dtd_entities(text.to_string(), false);
        assert!(
            out.contains("[1] in the body"),
            "the body must come through untouched; got:\n{out}"
        );
        let doc = crate::ocf::parse_xml(&out).expect("a valid document must still parse");
        let ps: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("p"))
            .filter_map(|n| n.text().map(str::to_string))
            .collect();
        assert_eq!(ps[0], "A footnote marker [1] in the body.");
        assert_eq!(ps[1], "a\u{a0}b");
    }

    /// The DOCTYPE's own `>` is not the first `>` after it: an internal
    /// subset is full of them. Nor is a `]` inside a quoted public
    /// identifier the subset's close.
    #[test]
    fn doctype_span_is_bounded_correctly() {
        // No subset, `[` and `>` further down the document.
        let (dt, subset) = doctype_span("<!DOCTYPE html SYSTEM \"a.dtd\">\n<p>[x]</p>").unwrap();
        assert_eq!(dt, "<!DOCTYPE html SYSTEM \"a.dtd\">");
        assert_eq!(subset, None);

        // A subset: the declaration ends *after* it, not at the `>` of the
        // `<!ENTITY>` inside it, and the reported range is its contents.
        let text = "<!DOCTYPE html [<!ENTITY x \"&#65;\">]>\n<p>y</p>";
        let (dt, subset) = doctype_span(text).unwrap();
        assert_eq!(dt, "<!DOCTYPE html [<!ENTITY x \"&#65;\">]>");
        assert_eq!(subset.map(|r| &dt[r]), Some("<!ENTITY x \"&#65;\">"));

        // Brackets inside a quoted literal belong to the literal.
        let (dt, subset) =
            doctype_span("<!DOCTYPE html PUBLIC \"a[b]c\" \"d.dtd\">\n<p>z</p>").unwrap();
        assert_eq!(dt, "<!DOCTYPE html PUBLIC \"a[b]c\" \"d.dtd\">");
        assert_eq!(subset, None, "the ']' is inside the public identifier");

        // A `]` inside an entity value does not close the subset: cutting it
        // short there would drop `y`'s declaration, and a declared entity
        // reported as undeclared is a fatal.
        let text = "<!DOCTYPE html [<!ENTITY x \"]\"><!ENTITY y \"&#66;\">]>\n<p>z</p>";
        let (dt, subset) = doctype_span(text).unwrap();
        assert_eq!(
            subset.map(|r| &dt[r]),
            Some("<!ENTITY x \"]\"><!ENTITY y \"&#66;\">")
        );
        assert_eq!(declared_entity_names(text), vec!["x", "y"]);
    }

    /// Only the prolog holds the DOCTYPE, and a comment or processing
    /// instruction holds anything. Each of these made the old scanner miss
    /// `a`'s declaration and report every `&a;` as an undeclared fatal.
    #[test]
    fn doctype_span_reads_the_prolog_as_xml_does() {
        let subset = "<!ENTITY a \"x\">";
        for (name, prolog, inside) in [
            ("doctype in a comment", "<!-- <!DOCTYPE x> -->", ""),
            ("doctype in a pi", "<?x <!DOCTYPE y> ?>", ""),
            ("quote in a subset comment", "", "<!-- don't -->"),
            ("quote in a subset pi", "", "<?x don't?>"),
        ] {
            let text = format!("{prolog}<!DOCTYPE html [{inside}{subset}]>\n<p>&a;</p>");
            let (dt, _) = doctype_span(&text).unwrap();
            assert!(dt.starts_with("<!DOCTYPE html"), "{name}: {dt}");
            assert_eq!(declared_entity_names(&text), vec!["a"], "{name}");
        }
        // A DOCTYPE after the root element is not the document's.
        assert!(doctype_span("<r/><!DOCTYPE html>").is_none());
    }

    /// The property the whole approach rests on: declarations are injected
    /// without adding a newline, so every position epubveri reports still
    /// points at the same place in the file the user actually has.
    #[test]
    fn declare_dtd_entities_preserves_line_numbers() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\n",
            "<p>&nbsp;</p>\n",
            "<h1 id=\"x\">t</h1>\n",
            "</body></html>",
        );
        let (out, _) = declare_dtd_entities(text.to_string(), false);
        assert_eq!(
            out.lines().count(),
            text.lines().count(),
            "no newline may be added"
        );
        let doc = crate::ocf::parse_xml(&out).unwrap();
        let h1 = doc.descendants().find(|n| n.has_tag_name("h1")).unwrap();
        let pos = doc.text_pos_at(h1.range().start);
        assert_eq!((pos.row, pos.col), (5, 1), "h1 is on line 5, column 1");
    }

    /// The byte contract a converter relies on: the output is the input with
    /// exactly `len` bytes inserted at `at`, so a node range read off the
    /// output maps back by subtracting `len`. Non-ASCII before the DOCTYPE
    /// and in the body keeps bytes and chars apart; both DOCTYPE shapes (with
    /// and without an internal subset) are covered.
    #[test]
    fn declare_dtd_entities_reports_the_insertion_in_bytes() {
        let doctype = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\"";
        for subset in ["", " [<!ENTITY own \"é\">]"] {
            let text = format!(
                "<?xml version=\"1.0\"?><!-- çığ -->\n{doctype}{subset}>\n\
                 <html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\n\
                 <p>ş&rsquo;ö&nbsp;ü</p><h1 id=\"x\">Ğ</h1>\n</body></html>"
            );
            let (out, shift) = declare_dtd_entities(text.clone(), false);
            let s = shift.expect("an EPUB 2 document needing declarations");
            assert_eq!(out.len(), text.len() + s.len);
            assert_eq!(&out[..s.at], &text[..s.at]);
            assert_eq!(&out[s.at + s.len..], &text[s.at..]);
            assert!(out[s.at..s.at + s.len].contains("<!ENTITY rsquo"));
            let doc = crate::ocf::parse_xml(&out).unwrap();
            let h1 = doc.descendants().find(|n| n.has_tag_name("h1")).unwrap();
            let r = h1.range();
            assert!(r.start >= s.at + s.len);
            assert_eq!(
                &text[r.start - s.len..r.end - s.len],
                "<h1 id=\"x\">Ğ</h1>",
                "subset {subset:?}"
            );
        }
        let plain = format!("{doctype}>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"/>");
        assert_eq!(declare_dtd_entities(plain, false).1, None);
    }

    /// The public lookup answers for every name the DTDs define - the
    /// table and the five XML predefines, which the table leaves out - and
    /// for nothing else, HTML5-only names included.
    #[test]
    fn xhtml_entity_covers_the_dtd_sets_and_the_xml_predefines() {
        assert_eq!(xhtml_entity("nbsp"), Some('\u{a0}'));
        assert_eq!(xhtml_entity("rsquo"), Some('\u{2019}'));
        assert_eq!(xhtml_entity("amp"), Some('&'));
        assert_eq!(xhtml_entity("apos"), Some('\''));
        for name in ["NewLine", "NBSP", "nbsp;", "&nbsp", ""] {
            assert_eq!(xhtml_entity(name), None, "{name:?}");
        }
        for (name, cp) in XHTML_NAMED_ENTITIES {
            assert_eq!(xhtml_entity(name), char::from_u32(*cp), "{name}");
            assert!(!PREDEFINED_ENTITIES.contains(name), "{name}");
        }
        assert_eq!(XHTML_NAMED_ENTITIES.len() + PREDEFINED_ENTITIES.len(), 253);
    }

    /// EPUB 3 is deliberately untouched: a named reference other than the
    /// predefined five is a real error there, and making it parse would
    /// paper over the RSC-016 that should fire.
    #[test]
    fn declare_dtd_entities_leaves_epub3_alone() {
        let text = "<!DOCTYPE html>\n<html><body><p>a&nbsp;b</p></body></html>";
        assert_eq!(declare_dtd_entities(text.to_string(), true).0, text);
        // ... and so is an EPUB 2 document with no XHTML DTD to promise them.
        assert_eq!(declare_dtd_entities(text.to_string(), false).0, text);
    }

    /// Only entities the DTD actually declares are covered; an invented one
    /// stays undeclared, so the parse still fails and `check_entities`
    /// still reports it (the #12 invariant).
    #[test]
    fn declare_dtd_entities_ignores_nonstandard_names() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
            "<html><body><p>a&madeupname;b</p></body></html>",
        );
        let (out, _) = declare_dtd_entities(text.to_string(), false);
        assert_eq!(out, text, "nothing to declare");
        assert!(crate::ocf::parse_xml(&out).is_err());
        let mut report = Report::default();
        check_entities(text, "c.xhtml", false, &mut report);
        assert_eq!(
            report.messages.iter().map(|m| m.rule).collect::<Vec<_>>(),
            vec![Some("htm.entity.undeclared")],
            "the scan must still own this one"
        );
    }

    /// A document that already has an internal subset must get our
    /// declarations *inside* it - a second `[...]` would be malformed - and
    /// its own declaration of a name must win over ours.
    #[test]
    fn declare_dtd_entities_merges_into_an_existing_internal_subset() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\" [\n",
            "  <!ENTITY nbsp \"X\">\n",
            "]>\n",
            "<html><body><p>a&nbsp;b&mdash;c</p></body></html>",
        );
        let (out, _) = declare_dtd_entities(text.to_string(), false);
        assert_eq!(out.matches('[').count(), 1, "no second internal subset");
        let doc = crate::ocf::parse_xml(&out).unwrap();
        let p = doc.descendants().find(|n| n.has_tag_name("p")).unwrap();
        assert_eq!(
            p.text(),
            Some("aXb\u{2014}c"),
            "the document's own &nbsp; wins; &mdash; comes from ours"
        );
    }

    /// An entity mentioned only inside a comment isn't a reference, so
    /// there is nothing to declare and the text is left alone.
    #[test]
    fn declare_dtd_entities_ignores_entities_in_comments() {
        let text = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
            "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
            "<html><body><!-- &nbsp; --><p>x</p></body></html>",
        );
        assert_eq!(declare_dtd_entities(text.to_string(), false).0, text);
    }

    /// Every name the table offers must actually be declarable: a bad code
    /// point would produce a declaration that fails to parse.
    /// The named-entity table is a lookup: two entries for one name would
    /// make the first silently shadow the second, and a name that is also
    /// one of the five predefined entities would be declared twice in an
    /// augmented document. Neither is reachable through a fixture - both
    /// produce a document that still parses - so only a table invariant
    /// catches them.
    #[test]
    fn named_entities_are_unique_and_disjoint_from_predefined() {
        let mut seen = std::collections::BTreeSet::new();
        for (name, _) in XHTML_NAMED_ENTITIES {
            assert!(seen.insert(*name), "'{name}' appears twice in the table");
            assert!(
                !PREDEFINED_ENTITIES.contains(name),
                "'{name}' is XML-predefined and must not also be in the table"
            );
        }
    }

    #[test]
    fn every_table_entry_declares_and_parses() {
        let refs: String = XHTML_NAMED_ENTITIES
            .iter()
            .map(|(n, _)| format!("&{n};"))
            .collect();
        let text = format!(
            concat!(
                "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\"\n",
                "  \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n",
                "<html><body><p>{}</p></body></html>",
            ),
            refs
        );
        let (out, _) = declare_dtd_entities(text, false);
        let doc = crate::ocf::parse_xml(&out).expect("all 248 must parse");
        let p = doc.descendants().find(|n| n.has_tag_name("p")).unwrap();
        let got: Vec<char> = p.text().unwrap().chars().collect();
        assert_eq!(got.len(), XHTML_NAMED_ENTITIES.len());
        for (i, (name, cp)) in XHTML_NAMED_ENTITIES.iter().enumerate() {
            assert_eq!(
                got[i],
                char::from_u32(*cp).unwrap(),
                "&{name}; expanded to the wrong character"
            );
        }
    }

    /// Names of the attributes `check_obsolete_attrs` flags, sorted, so a test
    /// can assert the exact set for a given content-model version (#107 / #30).
    fn obsolete_attrs(xhtml: &str, is_epub3: bool) -> Vec<String> {
        let d = crate::ocf::parse_xml(xhtml).unwrap();
        let mut report = Report::new();
        check_obsolete_attrs(&d, "content.xhtml", is_epub3, &mut report);
        let mut names: Vec<String> = report
            .messages
            .iter()
            .filter(|m| m.rule == Some("htm.obsolete_attribute"))
            .map(|m| m.params[0].clone())
            .collect();
        names.sort();
        names
    }

    /// Doitsu's #107 body: obsolete/presentational attributes on their legacy
    /// hosts. `{ns}` lets the same markup stand in for EPUB 2 and EPUB 3.
    fn word_html(ns: &str) -> String {
        format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"{ns}>
<head><title>t</title></head>
<body vlink="purple" link="blue">
<h1 vlink="purple" link="blue">t</h1>
<p><br clear="all"/></p>
<p><a name="_ftn3">fn</a></p>
<hr width="33%" size="1"/>
</body></html>"#
        )
    }

    #[test]
    fn obsolete_body_presentation_attributes_are_one_rule() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head>
<body alink="red" link="blue" vlink="purple" text="black" bgcolor="white" background="b.png">
<table bgcolor="white" background="b.png"><tr><td>x</td></tr></table>
</body></html>"#;
        for v3 in [true, false] {
            assert_eq!(
                obsolete_attrs(doc, v3),
                vec![
                    "alink",
                    "background",
                    "background",
                    "bgcolor",
                    "bgcolor",
                    "link",
                    "text",
                    "vlink"
                ],
                "epub3={v3}"
            );
        }
    }

    #[test]
    fn obsolete_attrs_epub3_omits_a_name() {
        // EPUB 3 (XHTML5): epubcheck flags link/vlink/clear/width/size but still
        // permits `name` on `<a>`, so we must not report it - matches Doitsu's
        // epub3_word_html_attrs.epub output exactly.
        let epub3 = r#" xmlns:epub="http://www.idpf.org/2007/ops""#;
        assert_eq!(
            obsolete_attrs(&word_html(epub3), true),
            vec!["clear", "link", "link", "size", "vlink", "vlink", "width"]
        );
    }

    #[test]
    fn obsolete_attrs_epub2_includes_a_name() {
        // EPUB 2 (OPS 2.0.1): same set plus `name` on `<a>`, which epubcheck's
        // EPUB 2 content model rejects.
        assert_eq!(
            obsolete_attrs(&word_html(""), false),
            vec![
                "clear", "link", "link", "name", "size", "vlink", "vlink", "width"
            ]
        );
    }

    #[test]
    fn obsolete_attrs_leave_valid_hosts_alone() {
        // The host-specific names stay valid on other elements: `name` on
        // `<meta>`/`<input>`/`<select>`, `width`/`height` on `<img>`, `size` on
        // `<input>`. None of these may be flagged, in either version - a global
        // denial here would misfire on the near-universal `<meta name>`.
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>t</title><meta name="author" content="x"/></head>
<body>
<img src="a.png" width="10" height="20" alt=""/>
<input name="q" size="8"/>
<select name="s"><option>x</option></select>
<a name="anchor">still fine in epub2 only-context is handled elsewhere</a>
</body></html>"#;
        // `<a name>` is intentionally present: valid in EPUB 3, so epub3 must be
        // clean; EPUB 2 will flag exactly that one and nothing else here.
        assert!(obsolete_attrs(doc, true).is_empty());
        assert_eq!(obsolete_attrs(doc, false), vec!["name"]);
    }
}

/// The part of a malformed document that epubcheck's streaming parser handed
/// to its validators before the fatal error, rebuilt as a document: the text
/// up to the start of the token the error falls in, with the elements still
/// open at that point closed in order. Returns that text and the cut offset.
/// Everything before the cut is byte-for-byte the original, so a position
/// taken from the rebuilt document is a position in the real file.
///
/// For #139. epubcheck validates while it parses, so every schema finding
/// before the fatal error is still reported, while we built a DOM, got
/// nothing, and dropped them all. The caller validates the rebuilt document
/// and keeps only what Jing could have said by then: nothing at or after the
/// cut, and no end-of-element finding for an element the closers below
/// invented (see `opf.rs`).
///
/// The same kind of scanner as [`scan_references`]: comments, CDATA, PIs and
/// the DOCTYPE (internal subset included) are stepped over, and a `>` inside
/// a quoted value does not end a tag. It trusts what precedes the error to
/// be well-formed, which is the parser's own verdict, and returns `None` if
/// no element was opened before the cut (nothing to validate).
pub(crate) fn well_formed_prefix(text: &str, err_offset: usize) -> Option<(String, usize)> {
    let b = text.as_bytes();
    let err = err_offset.min(b.len());
    let find = |from: usize, pat: &[u8]| -> Option<usize> {
        b[from..]
            .windows(pat.len())
            .position(|w| w == pat)
            .map(|p| from + p + pat.len())
    };
    let mut stack: Vec<&str> = Vec::new();
    let mut opened_any = false;
    let mut i = 0usize;
    // A construct that runs past the end of the text (an unterminated quote,
    // comment or tag) ends the prefix at its own start, like any other token
    // the error falls in: what came before it was still validated there.
    while i < err {
        let rest = &b[i..];
        let end = if rest.starts_with(b"<!--") {
            let Some(e) = find(i + 4, b"-->") else { break };
            e
        } else if rest.starts_with(b"<![CDATA[") {
            let Some(e) = find(i + 9, b"]]>") else { break };
            e
        } else if rest.starts_with(b"<?") {
            let Some(e) = find(i + 2, b"?>") else { break };
            e
        } else if rest.starts_with(b"<!") {
            // DOCTYPE: up to the first `>` outside quotes and outside `[...]`.
            let (mut j, mut quote, mut depth) = (i + 2, 0u8, 0u32);
            let close = loop {
                let Some(&c) = b.get(j) else { break None };
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'[' {
                    depth += 1;
                } else if c == b']' {
                    depth = depth.saturating_sub(1);
                } else if c == b'>' && depth == 0 {
                    break Some(j + 1);
                }
                j += 1;
            };
            let Some(close) = close else { break };
            close
        } else if rest.starts_with(b"<") {
            let (mut j, mut quote) = (i + 1, 0u8);
            let close = loop {
                let Some(&c) = b.get(j) else { break None };
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break Some(j + 1);
                }
                j += 1;
            };
            let Some(close) = close else { break };
            if close > err {
                break;
            }
            let inner = &text[i + 1..close - 1];
            if let Some(name) = inner.strip_prefix('/') {
                let name = name.trim_end_matches(crate::xmlext::is_xml_space);
                if stack.last() == Some(&name) {
                    stack.pop();
                } else {
                    // The parser would have stopped here; the error is
                    // expected at or before this point.
                    break;
                }
            } else {
                let name_end = inner
                    .find(|c: char| crate::xmlext::is_xml_space(c) || c == '/')
                    .unwrap_or(inner.len());
                if !inner.ends_with('/') {
                    stack.push(&inner[..name_end]);
                }
                opened_any = true;
            }
            close
        } else {
            i + rest.iter().position(|&c| c == b'<').unwrap_or(rest.len())
        };
        if end > err {
            break;
        }
        i = end;
    }
    if !opened_any {
        return None;
    }
    let mut out = String::with_capacity(i + stack.len() * 16);
    out.push_str(&text[..i]);
    for name in stack.iter().rev() {
        out.push_str("</");
        out.push_str(name);
        out.push('>');
    }
    Some((out, i))
}

/// Reference-bearing attribute values found by scanning raw text, each with
/// the byte offset of the value itself.
///
/// For the parse-error path (#73): when a content document is not
/// well-formed there is no DOM to walk, and every reference in it goes
/// unchecked — a book with a missing stylesheet *and* a stray `&` reported
/// only the entity. epubcheck's parser is streaming, so it has already
/// registered whatever it passed before the failure and still reports it.
/// This recovers the same set from the text.
///
/// **A scanner, not a regex.** Comments, CDATA sections, processing
/// instructions and the DOCTYPE (including an internal subset, whose `>`
/// characters would otherwise end the declaration early) are skipped by
/// construction, and a `>` inside a quoted attribute value does not end a
/// tag. Those are exactly the false positives a naive search would invent,
/// and the reason this is ~60 lines rather than one line.
///
/// Values are returned in document order with their offsets, so a caller can
/// keep only what precedes the parse error — matching epubcheck, which loses
/// everything *after* it.
///
/// Only quoted values are taken. An unquoted one is malformed XML, and on
/// this path the document is malformed already; guessing where such a value
/// ends is how a scanner starts inventing references.
pub(crate) fn scan_references(text: &str) -> Vec<(String, usize)> {
    /// Matched on the local name, so `xlink:href` counts as `href` — the
    /// same names the DOM attribute walk reads.
    const NAMES: [&str; 6] = ["src", "href", "data", "poster", "altimg", "cite"];

    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;

    while i < b.len() {
        let Some(rel) = text[i..].find('<') else {
            break;
        };
        let mut j = i + rel;

        if text[j..].starts_with("<!--") {
            i = text[j..].find("-->").map_or(b.len(), |r| j + r + 3);
            continue;
        }
        if text[j..].starts_with("<![CDATA[") {
            i = text[j..].find("]]>").map_or(b.len(), |r| j + r + 3);
            continue;
        }
        if text[j..].starts_with("<?") {
            i = text[j..].find("?>").map_or(b.len(), |r| j + r + 2);
            continue;
        }
        if text[j..].starts_with("<!") {
            // A DOCTYPE may carry an internal subset in brackets, whose own
            // `>` characters must not be taken for the end of it.
            let subset = text[j..].find('[');
            let gt = text[j..].find('>');
            i = match (subset, gt) {
                (Some(s), Some(g)) if s < g => text[j + s..]
                    .find(']')
                    .and_then(|e| text[j + s + e..].find('>').map(|g2| j + s + e + g2 + 1))
                    .unwrap_or(b.len()),
                (_, Some(g)) => j + g + 1,
                _ => b.len(),
            };
            continue;
        }

        // A start tag. Walk its attributes until an unquoted `>`.
        j += 1;
        while j < b.len() && b[j] != b'>' {
            if b[j] != b'=' {
                j += 1;
                continue;
            }
            // Back up over the attribute name that this `=` belongs to.
            //
            // ASCII whitespace only, and not by accident. `(byte as char)
            // .is_whitespace()` reads a lone UTF-8 continuation byte as a
            // Latin-1 code point, and two of those are Unicode whitespace:
            // 0x85 (NEL) and 0xA0 (NBSP). They sit inside `Å` (C3 85) and `à`
            // (C3 A0), so the walk stopped mid-character and the slice below
            // panicked on `<p title=Voilà=oui>`. XML whitespace is ASCII anyway.
            let mut ns = j;
            while ns > 0 && b[ns - 1].is_ascii_whitespace() {
                ns -= 1;
            }
            let name_end = ns;
            while ns > 0 && !b[ns - 1].is_ascii_whitespace() && b[ns - 1] != b'<' {
                ns -= 1;
            }
            let name = &text[ns..name_end];
            let local = name.rsplit(':').next().unwrap_or(name);

            // Then forward to the quoted value.
            let mut v = j + 1;
            while v < b.len() && b[v].is_ascii_whitespace() {
                v += 1;
            }
            if v >= b.len() || (b[v] != b'"' && b[v] != b'\'') {
                j += 1;
                continue;
            }
            let quote = b[v] as char;
            let Some(end_rel) = text[v + 1..].find(quote) else {
                return out;
            };
            let end = v + 1 + end_rel;
            if NAMES.iter().any(|n| local.eq_ignore_ascii_case(n)) {
                out.push((text[v + 1..end].to_string(), v + 1));
            }
            j = end + 1;
        }
        i = j + 1;
    }
    out
}

#[cfg(test)]
mod well_formed_prefix_tests {
    use super::well_formed_prefix;

    /// The prefix up to the error offset (given as the index of `|`, which is
    /// removed), its open elements closed.
    fn cut(marked: &str) -> Option<String> {
        let at = marked.find('|').expect("test text marks the error with |");
        let text = marked.replacen('|', "", 1);
        well_formed_prefix(&text, at).map(|(s, _)| s)
    }

    #[test]
    fn cuts_at_the_token_the_error_falls_in_and_closes_what_is_open() {
        // #139's own shape: a stray end tag, error at its `<`.
        assert_eq!(
            cut("<html><body><li>a</li>|</ul></body></html>").as_deref(),
            Some("<html><body><li>a</li></body></html>")
        );
        // Error inside a text run: the run goes, the tags before it stay.
        assert_eq!(
            cut("<html><body><p>a |& b</p></body></html>").as_deref(),
            Some("<html><body><p></p></body></html>")
        );
        // An unterminated quote runs to the end: cut at its tag.
        assert_eq!(
            cut("<html><body><li>a</li><p class=\"x>y|</p></body></html>").as_deref(),
            Some("<html><body><li>a</li></body></html>")
        );
        // A `>` inside a quoted value does not end the tag, and comments,
        // CDATA, PIs and a DOCTYPE with an internal subset are stepped over.
        assert_eq!(
            cut("<!DOCTYPE html [<!ENTITY a \"x>\">]><?p ?><html><!-- <b> --><body title=\"a>b\"><![CDATA[<i>]]>|</x>")
                .as_deref(),
            Some("<!DOCTYPE html [<!ENTITY a \"x>\">]><?p ?><html><!-- <b> --><body title=\"a>b\"><![CDATA[<i>]]></body></html>")
        );
        // Self-closing elements are not left open.
        assert_eq!(
            cut("<html><body><br/><img src=\"a\" />|</x>").as_deref(),
            Some("<html><body><br/><img src=\"a\" /></body></html>")
        );
        // Nothing opened before the error: nothing to validate.
        assert_eq!(cut("<?xml version=\"1.0\"?>\n|<html"), None);
    }
}

#[cfg(test)]
mod scan_reference_tests {
    use super::scan_references;

    fn vals(t: &str) -> Vec<String> {
        scan_references(t).into_iter().map(|(v, _)| v).collect()
    }

    #[test]
    fn takes_reference_attributes_in_document_order() {
        assert_eq!(
            vals(
                r#"<html><head><link href="a.css"/></head><body><img src="b.png"/></body></html>"#
            ),
            ["a.css", "b.png"]
        );
        // Local-name matching, so SVG's namespaced spelling counts.
        assert_eq!(vals(r#"<image xlink:href="c.png"/>"#), ["c.png"]);
        // Not a reference attribute.
        assert!(vals(r#"<p class="src" id="href">x</p>"#).is_empty());
    }

    #[test]
    fn skips_what_a_naive_search_would_invent() {
        // These are the false positives the issue worried about, and the
        // reason this is a scanner: every one of them contains text that
        // looks exactly like a reference.
        assert!(vals(r#"<!-- <img src="ghost.png"/> -->"#).is_empty());
        // A `>` *inside* the comment, before the fake reference. Without this
        // the case above passes even with the comment branch deleted — the
        // `<!` branch skips to the first `>`, which happens to be past the
        // fake `<img>`. Verified by deleting that branch and watching only
        // this line fail.
        assert!(vals(r#"<!-- a > b <img src="ghost.png"/> -->"#).is_empty());
        assert!(vals(r#"<![CDATA[ <img src="ghost.png"/> ]]>"#).is_empty());
        assert!(vals(r#"<?xml-stylesheet href="ghost.css"?>"#).is_empty());
        assert!(vals(r#"<!DOCTYPE html [ <!ENTITY x "<img src='ghost.png'/>"> ]><p/>"#).is_empty());
        // A real reference after each of them is still found, so the skip
        // does not run away with the rest of the document.
        assert_eq!(
            vals(r#"<!-- <img src="ghost.png"/> --><img src="real.png"/>"#),
            ["real.png"]
        );
        assert_eq!(
            vals(r#"<!DOCTYPE html [ <!ENTITY x "y"> ]><img src="real.png"/>"#),
            ["real.png"]
        );
    }

    #[test]
    fn a_greater_than_inside_a_value_does_not_end_the_tag() {
        assert_eq!(
            vals(r#"<a title="a > b" href="real.html">x</a>"#),
            ["real.html"]
        );
    }

    #[test]
    fn an_unquoted_value_is_left_alone() {
        // Malformed, and guessing where it ends is how a scanner starts
        // inventing references. The quoted one beside it is still taken.
        assert_eq!(vals(r#"<img src=bare.png href="real.png"/>"#), ["real.png"]);
    }

    #[test]
    fn offsets_point_at_the_value() {
        let t = r#"<img src="a.png"/>"#;
        let (v, off) = scan_references(t).into_iter().next().expect("one");
        assert_eq!(&t[off..off + v.len()], "a.png");
    }

    /// Found by fuzzing: a non-ASCII letter whose UTF-8 encoding carries byte
    /// 0x85 or 0xA0 (`Å`, `à`) next to an `=` stopped the backward walk inside
    /// the character, and slicing there panicked. Every such letter must be a
    /// non-event, whatever side of the `=` it lands on.
    #[test]
    fn a_multibyte_letter_next_to_an_equals_sign_is_not_a_boundary() {
        for t in [
            r#"<p title=Voilà=oui><img src="a.png"/></p>"#,
            r#"<p title=Å=x href="b.css">"#,
            r#"<p à="x" src="c.png">"#,
            "<p x=\u{85}=y src=\"d.png\">",
            "<p title=\u{A0}\u{A0}= href=\"e.css\">",
        ] {
            let _ = scan_references(t);
        }
        assert_eq!(
            vals(r#"<p title=Voilà=oui><img src="a.png"/></p>"#),
            ["a.png"]
        );
    }

    /// The shape #73 is about: the reference precedes the malformation, so a
    /// caller keeping only what comes before the parse error still gets it.
    #[test]
    fn a_reference_before_a_malformation_is_still_found() {
        let t = r#"<html><head><link href="missing.css"/></head><body><p>&bad;</p></body></html>"#;
        let refs = scan_references(t);
        assert_eq!(refs.len(), 1);
        assert!(refs[0].1 < t.find("&bad;").expect("the malformation"));
    }
}

/// HTML's two `<meta>` MUSTs (§ 4.2.5, see #147, MobileRead 374286 #394):
/// "Exactly one of the name, http-equiv, charset, and itemprop attributes
/// must be specified. If either name, http-equiv, or itemprop is specified,
/// then the content attribute must also be specified."
///
/// `schemas/xhtml.rng` does not model epubcheck's four disjoint `<meta>`
/// alternatives, on purpose (see its `metaEl`), so the three facts are
/// checked here, each once per element:
/// - none of the key attributes (`<meta content="true"/>` in a cover page);
///   RDFa's `property` counts as one, since a `meta` with `property` needs no
///   `name` (HTML+RDFa § 3.1, epubcheck's `meta.property.elem`);
/// - more than one of HTML's four, reported at the second;
/// - `name` or `itemprop` without `content` (`http-equiv` without it is
///   already the schema's RSC-005).
///
/// epubcheck 5.4.0 reports each as RSC-005. EPUB 3 only: XHTML 1.1 requires
/// only `content`, and epubcheck agrees.
pub(crate) fn check_meta_attributes(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
    for el in doc.descendants().filter(|n| {
        n.is_element()
            && n.tag_name().name() == "meta"
            && n.tag_name().namespace() == Some(XHTML_NS)
    }) {
        if META_KEY_ATTRIBUTES
            .iter()
            .all(|a| el.attr_no_ns(a).is_none())
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                "element \"meta\" missing one or more required attributes; expected attribute \"name\", \"http-equiv\", \"charset\", \"itemprop\" or \"property\"",
                path,
                el,
                "htm.meta.missing_key_attribute",
                Vec::new(),
            );
            continue;
        }
        let mut keys = el
            .attributes()
            .filter(|a| a.namespace().is_none() && HTML_META_KEYS.contains(&a.name()));
        if let (Some(first), Some(second)) = (keys.next(), keys.next()) {
            report.push_node_attr(
                RSC_005,
                Severity::Error,
                format!(
                    "attribute \"{}\" not allowed here; element \"meta\" takes only one of \"name\", \"http-equiv\", \"charset\" and \"itemprop\", and already has \"{}\"",
                    second.name(),
                    first.name()
                ),
                path,
                el,
                second,
                "htm.meta.more_than_one_key_attribute",
                vec![first.name().to_string(), second.name().to_string()],
            );
        }
        // With `http-equiv` present the schema (`metaEl`) already reports the
        // missing `content`; one fact, said once.
        let no_content_key = ["name", "itemprop"]
            .into_iter()
            .find(|a| el.attr_no_ns(a).is_some());
        if let (Some(key), None, None) = (
            no_content_key,
            el.attr_no_ns("content"),
            el.attr_no_ns("http-equiv"),
        ) {
            report.push_node(
                RSC_005,
                Severity::Error,
                format!(
                    "element \"meta\" missing required attribute \"content\"; \"{key}\" requires it"
                ),
                path,
                el,
                "htm.meta.missing_content",
                vec![key.to_string()],
            );
        }
    }
}

/// HTML's four (§ 4.2.5), of which exactly one must be specified.
const HTML_META_KEYS: [&str; 4] = ["name", "http-equiv", "charset", "itemprop"];

/// What makes a `<meta>` mean something: HTML's four and RDFa's `property`.
const META_KEY_ATTRIBUTES: [&str; 5] = ["name", "http-equiv", "charset", "itemprop", "property"];

/// RSC-005: a `role` the element may not take, and an ARIA attribute its role
/// requires (`aria_roles` has the tables and where they come from). EPUB 3
/// content documents only, XHTML elements only.
///
/// This used to be out of scope on purpose: the vocabulary was checked, the
/// pairing was not, because being wrong here tells an author that their
/// accessibility markup invalidates their book. The tables are now extracted
/// from epubcheck's own grammar, united across an element's variants so that
/// no variant is stricter here, and compared with 5.4.0 book by book.
///
/// Two findings are left to `schemas/xhtml.rng`, which already makes them: a
/// value that is no role at all, and a `body` role outside its four. What
/// this adds is a known role on the wrong element, and a value that is right
/// once trimmed but not as written - epubcheck compares the attribute exactly,
/// so `role=" doc-chapter"` is invalid there.
pub(crate) fn check_role_placement(doc: &roxmltree::Document, path: &str, report: &mut Report) {
    use crate::aria_roles::{ALL_ROLES, ELEMENT_ROLES, REQUIRED_ATTRS};
    const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
    const BODY_ROLES: &[&str] = &["application", "document", "none", "presentation"];
    for el in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(XHTML_NS))
    {
        let Some(role) = el.attr_no_ns("role") else {
            continue;
        };
        let name = el.tag_name().name();
        // Where the extracted table and epubcheck disagree, measured against
        // 5.4.0 one element at a time (2026-09-25), the measurement wins:
        // - `html`: `schemas/xhtml.rng` already rejects any role there;
        // - `noscript`: epubcheck accepts a role on it, in head and in body,
        //   although its grammar pattern names none;
        // - `meta`: the extraction united it with another `meta` pattern and
        //   allowed three roles; epubcheck allows none.
        const SKIP: &[&str] = &["html", "noscript"];
        if SKIP.contains(&name) {
            continue;
        }
        let allowed: Option<&[&str]> = if name == "meta" {
            Some(&[])
        } else {
            let Some((_, allowed)) = ELEMENT_ROLES.iter().find(|(e, _)| *e == name) else {
                continue;
            };
            *allowed
        };
        let trimmed = role.split_whitespace().collect::<Vec<_>>().join(" ");
        let known = ALL_ROLES.contains(&trimmed.as_str());
        // An element that takes any role still takes only a role, spelled
        // exactly.
        let fits = |v: &str| allowed.unwrap_or(ALL_ROLES).contains(&v);
        if !fits(role) {
            // The grammar already reports an unknown value, and a body role
            // outside its four; do not say it twice.
            let grammar_says_it =
                !known || (name == "body" && !BODY_ROLES.contains(&trimmed.as_str()));
            if !grammar_says_it {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    format!("value of attribute \"role\" is invalid: \"{name}\" may not take the role \"{role}\""),
                    path,
                    el,
                    "htm.aria.role_not_allowed_on_element",
                    vec![role.to_string(), name.to_string()],
                );
            }
            continue;
        }
        for (_, attr) in REQUIRED_ATTRS.iter().filter(|(r, _)| *r == role) {
            if el.attr_no_ns(attr).is_none() {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    format!("element \"{name}\" missing required attribute \"{attr}\" (its role is \"{role}\")"),
                    path,
                    el,
                    "htm.aria.role_missing_required_attribute",
                    vec![attr.to_string(), role.to_string()],
                );
            }
        }
    }
}

#[cfg(test)]
mod meta_attribute_tests {
    use crate::report::Report;

    /// The rule keys of what `check_meta_attributes` says about `head`.
    fn rules(head: &str) -> Vec<&'static str> {
        let xml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title>{head}</head><body><p itemscope=""><meta itemprop="a" content="b"/></p></body></html>"#
        );
        let d = crate::ocf::parse_xml(&xml).unwrap();
        let mut report = Report::new();
        super::check_meta_attributes(&d, "c.xhtml", &mut report);
        report.messages.iter().filter_map(|m| m.rule).collect()
    }

    const NO_KEY: &str = "htm.meta.missing_key_attribute";
    const TWO_KEYS: &str = "htm.meta.more_than_one_key_attribute";
    const NO_CONTENT: &str = "htm.meta.missing_content";

    #[test]
    fn a_meta_with_no_key_attribute_is_rsc005() {
        assert_eq!(rules(r#"<meta content="true"/>"#), [NO_KEY]);
        assert_eq!(rules(r#"<meta/>"#), [NO_KEY]);
        assert_eq!(rules(r#"<meta id="x" lang="en" content="y"/>"#), [NO_KEY]);
        // A `meta` in another namespace is not HTML's.
        assert!(rules(r#"<x:meta xmlns:x="urn:x" content="y"/>"#).is_empty());
    }

    #[test]
    fn a_meta_with_two_key_attributes_is_rsc005_at_the_second() {
        assert_eq!(
            rules(r#"<meta name="author" http-equiv="X-UA-Compatible" content="IE=edge"/>"#),
            [TWO_KEYS]
        );
        assert_eq!(
            rules(r#"<meta charset="utf-8" itemprop="a" content="b"/>"#),
            [TWO_KEYS]
        );
        // Three keys are still one fact.
        assert_eq!(
            rules(r#"<meta name="a" http-equiv="b" itemprop="c" content="d"/>"#),
            [TWO_KEYS]
        );
        // `property` is RDFa's, not one of HTML's four.
        assert!(rules(r#"<meta name="a" property="dcterms:title" content="b"/>"#).is_empty());
    }

    #[test]
    fn a_name_http_equiv_or_itemprop_without_content_is_rsc005() {
        assert_eq!(rules(r#"<meta name="author"/>"#), [NO_CONTENT]);
        assert_eq!(rules(r#"<meta itemprop="a"/>"#), [NO_CONTENT]);
        // The schema says this one.
        assert!(rules(r#"<meta http-equiv="refresh"/>"#).is_empty());
        assert_eq!(
            rules(r#"<meta name="Adept.resource" value="x"/>"#),
            [NO_CONTENT]
        );
        // The missing `content` is the schema's once `http-equiv` is there.
        assert_eq!(rules(r#"<meta name="a" http-equiv="b"/>"#), [TWO_KEYS]);
    }

    #[test]
    fn conforming_metas_draw_nothing() {
        for ok in [
            r#"<meta charset="utf-8"/>"#,
            r#"<meta name="cover" content="true"/>"#,
            r#"<meta http-equiv="default-style" content="x"/>"#,
            r#"<meta property="dcterms:title" content="x"/>"#,
            r#"<meta name="viewport" content="width=600, height=800"/>"#,
            r#"<meta name="a" content=""/>"#,
        ] {
            assert!(rules(ok).is_empty(), "{ok}");
        }
    }
}

#[cfg(test)]
mod role_placement_tests {
    use crate::report::Report;

    fn rules(body: &str) -> Vec<&'static str> {
        let xml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#
        );
        let d = crate::ocf::parse_xml(&xml).unwrap();
        let mut report = Report::new();
        super::check_role_placement(&d, "c.xhtml", &mut report);
        report.messages.iter().filter_map(|m| m.rule).collect()
    }

    /// Each case compared with epubcheck 5.4.0 on a book of its own
    /// (2026-09-25); the shelf's 52 role-bearing books draw nothing new.
    #[test]
    fn role_placement_matches_epubcheck() {
        const NOT_ALLOWED: &str = "htm.aria.role_not_allowed_on_element";
        const MISSING: &str = "htm.aria.role_missing_required_attribute";
        assert!(rules(r#"<section role="doc-chapter"><h1>x</h1></section>"#).is_empty());
        assert!(rules(r#"<img src="i.png" alt="x" role="doc-cover"/>"#).is_empty());
        assert!(rules(r#"<div role="figure"><p>x</p></div>"#).is_empty());
        assert_eq!(
            rules(r#"<section role="doc-pagefooter"><h1>x</h1></section>"#),
            [NOT_ALLOWED]
        );
        assert_eq!(
            rules(r#"<section role="button"><h1>x</h1></section>"#),
            [NOT_ALLOWED]
        );
        assert_eq!(rules(r#"<h1 role="note">x</h1>"#), [NOT_ALLOWED]);
        assert_eq!(rules(r#"<p>a<br role="separator"/>b</p>"#), [NOT_ALLOWED]);
        // Exact comparison, as in epubcheck.
        assert_eq!(
            rules(r#"<div role=" doc-chapter"><p>x</p></div>"#),
            [NOT_ALLOWED]
        );
        // Left to the grammar, which already reports them.
        assert!(rules(r#"<div role="doc-chapter region"><p>x</p></div>"#).is_empty());
        // Required attributes, whatever the element.
        assert_eq!(rules(r#"<h1 role="heading">x</h1>"#), [MISSING]);
        assert_eq!(rules(r#"<span role="checkbox">x</span>"#), [MISSING]);
        assert!(rules(r#"<h2 role="heading" aria-level="2">x</h2>"#).is_empty());
    }
}
