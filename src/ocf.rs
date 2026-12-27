//! OCF (Open Container Format) layer: the EPUB ZIP, the `mimetype` rules,
//! and locating the OPF package document via `META-INF/container.xml`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use zip::ZipArchive;

use crate::ids::*;
use crate::report::{Position, Report, Severity, XmlErrorKind};
use crate::unpacked::{Undeclared, Unpacked};
use crate::xmlext::NodeExt;
use crate::xmlguard;

/// Why [`parse_xml`] refused a document.
///
/// A thin wrapper over `roxmltree::Error` so the depth guard can report its
/// own reason instead of borrowing an unrelated parser variant. It exists
/// only because the guard runs *before* the parse - every call site either
/// formats this with `{e}` or hands it to [`is_entity_reference_error`] /
/// `Position::of_parse_error`, which is why adding it touched three
/// signatures rather than twenty call sites.
#[derive(Debug)]
pub(crate) enum XmlError {
    Parse(roxmltree::Error),
    /// Declined by [`xmlguard::check`] before the parser saw it.
    Refused(xmlguard::Refusal),
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // A repeated `xmlns` keeps the wording it had before roxmltree
            // 0.21.3 caught it as an empty-named namespace.
            XmlError::Parse(roxmltree::Error::DuplicatedNamespace(name, pos))
                if name.is_empty() =>
            {
                write!(f, "attribute 'xmlns' at {pos} is already defined")
            }
            XmlError::Parse(e) => write!(f, "{e}"),
            XmlError::Refused(r) => write!(f, "{r}"),
        }
    }
}

impl XmlError {
    /// Which [`XmlErrorKind`] this is, and the names
    /// [`Message::xml_error`](crate::report::Message::xml_error) documents for
    /// it, read from `text`, the source that was parsed.
    ///
    /// **A wildcard-free `match` over every roxmltree variant, on purpose.** A
    /// variant a new roxmltree adds then fails to compile here instead of
    /// landing in some kind unread; roxmltree's `Error` is not
    /// `#[non_exhaustive]`, which is what makes this possible.
    ///
    /// `xhtml` gates [`XmlErrorKind::VoidElementUnclosed`]: an OPF or NCX
    /// `<meta>` left open is an element with content, not a void one.
    pub(crate) fn kind(&self, text: &str, xhtml: bool) -> (XmlErrorKind, Vec<String>) {
        use roxmltree::Error as E;
        let none = Vec::new;
        match self {
            XmlError::Refused(_) => (XmlErrorKind::Refused, none()),
            XmlError::Parse(e) => match e {
                E::UnexpectedDeclaration(_) => (XmlErrorKind::XmlDeclarationMisplaced, none()),
                // The parser keeps the local name only (`lang` for a repeated
                // `xml:lang`); `params` carries the name as written, read at
                // the position, which is the repeated attribute's start. A
                // repeated default namespace comes with an empty name and is
                // written `xmlns`.
                E::DuplicatedNamespace(local, _) if local.is_empty() => {
                    (XmlErrorKind::DuplicateAttribute, vec!["xmlns".into()])
                }
                E::DuplicatedAttribute(local, pos) | E::DuplicatedNamespace(local, pos) => {
                    let name = name_at(text, *pos)
                        .filter(|n| n.rsplit(':').next() == Some(local.as_str()))
                        .unwrap_or(local);
                    (XmlErrorKind::DuplicateAttribute, vec![name.to_string()])
                }
                E::UnknownNamespace(prefix, _) => {
                    (XmlErrorKind::UnknownPrefix, vec![prefix.clone()])
                }
                E::UnexpectedCloseTag(expected, found, pos) => {
                    let local = expected.rsplit(':').next().unwrap_or(expected);
                    if xhtml && VOID_ELEMENTS.contains(&local) {
                        (XmlErrorKind::VoidElementUnclosed, vec![expected.clone()])
                    } else {
                        let kind = if closes_nothing_open(text, expected, found, *pos) {
                            XmlErrorKind::EndTagUnmatched
                        } else {
                            XmlErrorKind::EndTagMismatch
                        };
                        (kind, vec![expected.clone(), found.clone()])
                    }
                }
                E::InvalidComment(_) => (XmlErrorKind::InvalidComment, none()),
                E::UnknownEntityReference(name, _) => {
                    (XmlErrorKind::EntityReference, vec![name.clone()])
                }
                E::UnexpectedEntityCloseTag(_)
                | E::MalformedEntityReference(_)
                | E::EntityReferenceLoop(_)
                | E::EntityResolver(..) => (XmlErrorKind::EntityReference, none()),
                E::InvalidXmlPrefixUri(_)
                | E::UnexpectedXmlUri(_)
                | E::UnexpectedXmlnsUri(_)
                | E::InvalidElementNamePrefix(_) => (XmlErrorKind::ReservedNamespace, none()),
                E::UnclosedRootNode | E::UnexpectedEndOfStream => {
                    (XmlErrorKind::UnexpectedEnd, none())
                }
                E::NoRootNode => (XmlErrorKind::NoRoot, none()),
                E::InvalidAttributeValue(_)
                | E::InvalidName(_)
                | E::NonXmlChar(..)
                | E::InvalidChar(..)
                | E::InvalidChar2(..)
                | E::InvalidString(..)
                | E::InvalidExternalID(_)
                | E::InvalidCharacterData(_)
                | E::UnknownToken(_) => (XmlErrorKind::Syntax, none()),
                // `parse_xml` allows a DTD, so the first cannot arrive; the
                // limits are the parser's. Neither says the file is malformed.
                E::DtdDetected
                | E::NodesLimitReached
                | E::AttributesLimitReached
                | E::NamespacesLimitReached => (XmlErrorKind::Refused, none()),
            },
        }
    }

    /// Whether the parser ran out of input rather than meeting a bad token:
    /// a root that never closed, or a stream that ended mid-construct. Both
    /// report position 1:1 in roxmltree, so a caller looking for "how far did
    /// the parser get" must read them as the end of the text instead - the
    /// #139/#141 prefix check otherwise found nothing before 1:1 and checked
    /// nothing in a truncated document, its commonest shape.
    pub(crate) fn ran_out_of_input(&self) -> bool {
        matches!(
            self,
            XmlError::Parse(
                roxmltree::Error::UnclosedRootNode | roxmltree::Error::UnexpectedEndOfStream
            )
        )
    }

    /// The source position to report, mirroring `roxmltree::Error::pos`.
    /// The guard scans bytes rather than tracking rows, so it points at the
    /// start of the document - the file name is the actionable part.
    pub(crate) fn pos(&self) -> roxmltree::TextPos {
        match self {
            XmlError::Parse(e) => e.pos(),
            XmlError::Refused(_) => roxmltree::TextPos::new(1, 1),
        }
    }
}

/// Parse an XML document, allowing a `<!DOCTYPE>` declaration. Real-world
/// EPUB content documents commonly have one (e.g. `<!DOCTYPE html>`), and
/// roxmltree rejects any DTD by default as a security precaution. What makes
/// allowing one safe is not roxmltree alone: it stops entity *loops*, and
/// [`xmlguard::check`] bounds how far loop-free entities may inflate the
/// document. Before that guard existed this comment called DOCTYPEs safe on
/// the strength of the loop check, and a 1.6 KB book used 5 GB.
///
/// Nesting depth is *not* something roxmltree can be asked to bound - its
/// `nodes_limit` counts total nodes, and a real book has 100k+ of them at
/// depth 20, so no setting of it separates a deep document from a large
/// one. Hence the explicit pre-parse guard; see [`xmlguard::MAX_XML_DEPTH`].
pub(crate) fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, XmlError> {
    xmlguard::check(text).map_err(XmlError::Refused)?;
    let opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, opts).map_err(XmlError::Parse)
}

/// The XML name that begins at `pos` in `text`, as written: up to the first
/// character that cannot be part of one. roxmltree counts rows by `\n` and
/// columns in characters, from 1. `None` when the position is not inside
/// `text` or no name starts there.
fn name_at(text: &str, pos: roxmltree::TextPos) -> Option<&str> {
    let line = text.split('\n').nth(pos.row.checked_sub(1)? as usize)?;
    let start = line.char_indices().nth(pos.col.checked_sub(1)? as usize)?.0;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/' | '"' | '\''))
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// Whether the end tag `</found>` at `pos`, met while `expected` was open,
/// names no open element at all, rather than an ancestor of `expected`.
///
/// `true` only when the text settles it. The open elements come from our own
/// scan, so it has to agree with the parser on both things the parser said:
/// that this end tag stands at `pos` and that `expected` is innermost. Where
/// it does not (an entity brought the markup), the answer is `false`.
fn closes_nothing_open(text: &str, expected: &str, found: &str, pos: roxmltree::TextPos) -> bool {
    let Some((_, rest)) = line_split_at(text, pos) else {
        return false;
    };
    if !rest
        .strip_prefix("</")
        .is_some_and(|r| r.starts_with(found))
    {
        return false;
    }
    let at = rest.as_ptr() as usize - text.as_ptr() as usize;
    xmlguard::open_elements_at(text, at)
        .is_some_and(|open| open.last() == Some(&expected) && !open.contains(&found))
}

/// Whether a `roxmltree` parse error is an entity-reference problem — an
/// undeclared named entity (`&nbsp;` with no DTD declaration), a malformed
/// one (missing `;`), or a malformed *numeric* character reference (`&#0;`,
/// `&#zz;`), which the parser puts in the same two variants.
///
/// This is only half of a suppression, never the whole of it. When
/// `htm::check_raw`'s raw-text scanner (`check_entities`) has already
/// reported the defect, re-reporting the parse failure would double up two
/// Fatals on the one defect; when it has *not*, suppressing here would drop
/// the document from every remaining check and let a book with real errors
/// validate clean. So the caller pairs this with a check that a finding was
/// actually produced — see the content-document loop in `opf.rs`. Widening
/// this predicate without that pairing is how the silence keeps coming back.
///
/// Any other parse failure (mismatched/unclosed tags, stray `<`, …) is a
/// genuine well-formedness error nothing else catches.
pub(crate) fn is_entity_reference_error(err: &XmlError) -> bool {
    matches!(
        err,
        XmlError::Parse(
            roxmltree::Error::UnknownEntityReference(..)
                | roxmltree::Error::MalformedEntityReference(..)
        )
    )
}

/// HTML's void elements: the ones an author writes unclosed out of HTML habit
/// and which XHTML requires be self-closed: `<br/>`, not `<br>`.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Our own wording for the "unexpected close tag" parse error, replacing
/// roxmltree's `Display`. `None` for every other error, where the library's
/// wording stands.
///
/// **The library's phrasing inverts the problem.** `expected 'p' tag, not
/// 'body' at 12:1` calls neither of them an *end* tag, so it reads as though a
/// `<p>` element belonged where `<body>` appeared — the opposite of what
/// happened, which is that `</body>` arrived while `</p>` was still owed. It
/// also quotes names in a style nothing else here uses, so the sentence
/// changed hands mid-way once the opener clause below was appended to it.
/// Doitsu reported the pair on MobileRead (#177), against epubcheck's `The
/// element type "p" must be terminated by the matching end-tag "</p>"`.
///
/// **The reported position is the wrong end of the problem**, and that is the
/// other half. roxmltree and epubcheck both point at the close tag that could
/// not match — line 157, `</body>` — when what the author has to fix is the
/// `<hr>` at line 81. Reported by JSWolf on MobileRead (#174) with a book
/// whose single unterminated `<hr>` produced 74 identical errors from
/// epubcheck and one from us; ours named the right defect and still sent the
/// reader to the wrong line. The position stays where both tools put it (see
/// the call site) and the opening line is named in the text instead.
///
/// Walks the source counting starts and ends of that one element name, so a
/// legitimately nested pair earlier in the file cannot be mistaken for the
/// culprit; the unmatched one left on the stack is it. The opener clause is
/// dropped rather than guessed at when the scan cannot find one.
pub(crate) fn unterminated_element_message(
    text: &str,
    err: &XmlError,
    xhtml: bool,
) -> Option<String> {
    let XmlError::Parse(roxmltree::Error::UnexpectedCloseTag(expected, actual, pos)) = err else {
        return None;
    };
    // The local name, since that is what the source text carries a prefix on.
    let name = expected.rsplit(':').next().unwrap_or(expected);
    if name.is_empty() {
        return None;
    }
    let mut open_lines: Vec<usize> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut rest = line;
        while let Some(at) = rest.find('<') {
            let after = &rest[at + 1..];
            let (is_close, tail) = match after.strip_prefix('/') {
                Some(t) => (true, t),
                None => (false, after),
            };
            if let Some(t) = tail.strip_prefix(name)
                && t.chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || c == '>' || c == '/')
            {
                if is_close {
                    open_lines.pop();
                } else {
                    // Self-closing (`<hr/>`) opens nothing. Look ahead to this
                    // tag's `>` and check the character before it.
                    let self_closed = t
                        .find('>')
                        .is_some_and(|end| t[..end].trim_end().ends_with('/'));
                    if !self_closed {
                        open_lines.push(i + 1);
                    }
                }
            }
            rest = &rest[at + 1..];
        }
    }
    // Names are printed as the source spells them, prefix and all, so the
    // reader can search for the text they wrote.
    let opener = match open_lines.last() {
        Some(line) => format!("unclosed <{expected}> at line {line}; "),
        None => String::new(),
    };
    // For a void element the close tag is a red herring: the author did not
    // forget `</hr>`, they wrote HTML in an XHTML document, and there is
    // exactly one fix. Everywhere else the mismatched pair *is* the diagnosis.
    // Only in XHTML: an OPF's or NCX's `meta` left open has content to close.
    let problem = if xhtml && VOID_ELEMENTS.contains(&name) {
        format!("XHTML requires <{expected}/>")
    } else if closes_nothing_open(text, expected, actual, *pos) {
        // `XmlErrorKind::EndTagUnmatched`: the stray tag is the news, and
        // "expected" alone reads as though the open element were at fault.
        format!("found </{actual}>, but no <{actual}> is open here (expected </{expected}>)")
    } else {
        format!("expected </{expected}> but found </{actual}>")
    };
    Some(format!("{opener}{problem}"))
}

/// What to print after `… is not well-formed XML:` — ours for the one error
/// whose library wording misleads, the library's for the rest.
///
/// Every file we parse goes through here rather than through `{e}`, because
/// an unclosed element is not a content-document defect: it happens in an OPF,
/// an NCX or a `container.xml` just as readily, and a reader who met the clear
/// sentence once should not meet the backwards one next time.
pub(crate) fn parse_error_detail(text: &str, err: &XmlError, xhtml: bool) -> String {
    unterminated_element_message(text, err, xhtml)
        .or_else(|| illegal_char_reference_message(text, err))
        .or_else(|| reserved_pi_target_message(text, err))
        .unwrap_or_else(|| err.to_string())
}

/// The line holding `pos`, split there: what comes before it and what starts
/// at it. `None` when `pos` is not inside `text`. roxmltree counts rows by
/// `\n` and columns in characters, from 1.
fn line_split_at(text: &str, pos: roxmltree::TextPos) -> Option<(&str, &str)> {
    let line = text.split('\n').nth(pos.row.checked_sub(1)? as usize)?;
    let start = line.char_indices().nth(pos.col.checked_sub(1)? as usize)?.0;
    Some(line.split_at(start))
}

/// Our wording for a character reference that is well formed but names a
/// code point outside XML's `Char` production (XML 1.0 § 2.2; WFC Legal
/// Character, § 4.1). roxmltree reports it as a *malformed entity
/// reference*, which points at the syntax and calls a character reference
/// an entity reference; what the author has to fix is the code point.
///
/// `None` for a reference that really is malformed (`&#zz;`, `&#;`, `&#38`
/// with no `;`), where the library's wording is right.
fn illegal_char_reference_message(text: &str, err: &XmlError) -> Option<String> {
    let XmlError::Parse(roxmltree::Error::MalformedEntityReference(pos)) = err else {
        return None;
    };
    let rest = line_split_at(text, *pos)?.1.strip_prefix("&#")?;
    let (digits, radix) = match rest.strip_prefix('x') {
        Some(hex) => (hex, 16),
        None => (rest, 10),
    };
    let len = digits.find(';')?;
    let digits = &digits[..len];
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let written = format!("&#{}{digits};", if radix == 16 { "x" } else { "" });
    // Leading zeros are allowed and change nothing; past U+10FFFF the exact
    // value does not matter, so overflow reads as "too large".
    let value = u32::from_str_radix(digits, radix).ok();
    let message = match value {
        Some(cp) if cp <= 0x10_FFFF => {
            let legal =
                matches!(cp, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x1_0000..);
            if legal {
                return None;
            }
            let why = if (0xD800..=0xDFFF).contains(&cp) {
                "a surrogate, which XML does not allow as a character"
            } else {
                "which XML does not allow as a character"
            };
            format!("character reference '{written}' names U+{cp:04X}, {why}")
        }
        _ => format!(
            "character reference '{written}' is above U+10FFFF, the last Unicode code point"
        ),
    };
    Some(message)
}

/// Our wording for a processing instruction whose target is `xml` in some
/// other case (`<?XML ?>`, `<?XmL ?>`). XML 1.0 production [17] `PITarget`
/// reserves the name in every mix of case; roxmltree reports it as an
/// *invalid name token*, which sends the reader looking for a bad character
/// in a name that has none.
fn reserved_pi_target_message(text: &str, err: &XmlError) -> Option<String> {
    let XmlError::Parse(roxmltree::Error::InvalidName(pos)) = err else {
        return None;
    };
    let (before, rest) = line_split_at(text, *pos)?;
    let target = rest.get(..3)?;
    let ends = rest[3..]
        .chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || c == '?');
    (before.ends_with("<?") && target.eq_ignore_ascii_case("xml") && ends).then(|| {
        format!("processing instruction target '{target}' is reserved: XML forbids 'xml' in any case as a target")
    })
}

/// Manually scans the ZIP's raw bytes for a genuine exact-duplicate entry
/// name in the central directory - the `zip` crate's own reader can't
/// expose this (see the call site's comment), so this walks the End-Of-
/// Central-Directory record and each fixed-size (46-byte header) central-
/// directory record by hand, extracting just the raw name bytes. Returns
/// the first duplicate name found, or `None` if the structure can't be
/// located/parsed (never treated as an error itself - `ZipArchive` already
/// owns "is this a valid ZIP" reporting).
fn find_exact_duplicate_entry(bytes: &Raw) -> Option<String> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
    // The EOCD record is 22 bytes plus up to a 65535-byte comment; search
    // backward from the end within that window.
    let search_start = bytes.len().saturating_sub(22 + 65535);
    let eocd_pos = bytes
        .from(search_start)
        .windows(4)
        .rposition(|w| w == EOCD_SIG)
        .map(|p| search_start + p)?;
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let cd_count = le16(eocd_pos + 10)?;
    let cd_offset = bytes
        .get(eocd_pos + 16..eocd_pos + 20)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)?;

    let mut seen: HashSet<String> = HashSet::new();
    let mut pos = cd_offset;
    for _ in 0..cd_count {
        if bytes.get(pos..pos + 46).is_none() || !bytes.is_at(pos, &CD_SIG) {
            break;
        }
        let (name_len, extra_len, comment_len) =
            (le16(pos + 28)?, le16(pos + 30)?, le16(pos + 32)?);
        let name_start = pos + 46;
        let Some(name) = bytes.get(name_start..name_start + name_len) else {
            break;
        };
        let name = String::from_utf8_lossy(&name).into_owned();
        if !seen.insert(name.clone()) {
            return Some(name);
        }
        pos = name_start + name_len + extra_len + comment_len;
    }
    None
}

/// Each entry whose **local** file header gives a "version needed to
/// extract" other than 10, 20 or 45 (SPEC-004), with that value, in central
/// directory order. Walked by hand like [`find_exact_duplicate_entry`],
/// because the `zip` crate does not expose the field; a structure it cannot
/// follow yields nothing, as "is this a ZIP" is reported elsewhere. ZIP64
/// counts and offsets are not followed.
fn bad_version_needed(bytes: &Raw) -> Vec<(String, u16)> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
    const LH_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
    let mut out = Vec::new();
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let le32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let search_start = bytes.len().saturating_sub(22 + 65535);
    let Some(eocd) = bytes
        .from(search_start)
        .windows(4)
        .rposition(|w| w == EOCD_SIG)
        .map(|p| search_start + p)
    else {
        return out;
    };
    let (Some(count), Some(offset)) = (le16(eocd + 10), le32(eocd + 16)) else {
        return out;
    };
    let mut pos = offset as usize;
    for _ in 0..count {
        if !bytes.is_at(pos, &CD_SIG) {
            break;
        }
        let (Some(nl), Some(el), Some(cl), Some(lho)) = (
            le16(pos + 28),
            le16(pos + 30),
            le16(pos + 32),
            le32(pos + 42),
        ) else {
            break;
        };
        let (nl, el, cl, lho) = (nl as usize, el as usize, cl as usize, lho as usize);
        let Some(name) = bytes.get(pos + 46..pos + 46 + nl) else {
            break;
        };
        if bytes.is_at(lho, &LH_SIG)
            && let Some(v) = le16(lho + 4)
            && !matches!(v, 10 | 20 | 45)
        {
            out.push((String::from_utf8_lossy(&name).into_owned(), v));
        }
        pos += 46 + nl + el + cl;
    }
    out
}

/// A structural fault between the central directory and the entries it
/// describes, found by [`zip_structure_faults`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ZipFault {
    /// SPEC-008: the header's offset, shifted as readers shift it, does not
    /// land on a local file header.
    NoLocalHeader,
    /// SPEC-007: bit 3 is set, and no data descriptor follows the data.
    MissingDataDescriptor,
}

/// Each central directory entry that points at no local file header
/// (SPEC-008), or that sets bit 3 with no data descriptor after its data
/// (SPEC-007), by name, in central directory order.
///
/// **Offsets are read as readers read them.** Data in front of the archive
/// (a second archive, a stub) moves every local header by the same amount;
/// Java's `ZipFile`, the `zip` crate and Info-ZIP all add the difference
/// between where the central directory is and where the end record says it
/// is. So an entry is faulty only when that one shift does not reach a local
/// header for it: a book with a whole archive prepended stays clean, and one
/// whose `mimetype` data grew stays faulty, because `mimetype` did not move
/// and the rest did. The data descriptor is found by the central
/// directory's compressed size, with or without its optional signature.
/// ZIP64 sizes are not followed, and a structure the walk cannot follow
/// yields nothing, as elsewhere.
pub(crate) fn zip_structure_faults(bytes: &Raw) -> Vec<(String, ZipFault)> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
    const LH_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
    const DD_SIG: [u8; 4] = [0x50, 0x4B, 0x07, 0x08];
    let mut out = Vec::new();
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let le32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let search_start = bytes.len().saturating_sub(22 + 65535);
    let Some(eocd) = bytes
        .from(search_start)
        .windows(4)
        .rposition(|w| w == EOCD_SIG)
        .map(|p| search_start + p)
    else {
        return out;
    };
    let (Some(count), Some(cd_size), Some(cd_offset)) =
        (le16(eocd + 10), le32(eocd + 12), le32(eocd + 16))
    else {
        return out;
    };
    if cd_size == u32::MAX || cd_offset == u32::MAX {
        return out;
    }
    let Some(cd_start) = eocd.checked_sub(cd_size as usize) else {
        return out;
    };
    let Some(shift) = cd_start.checked_sub(cd_offset as usize) else {
        return out;
    };
    let mut pos = cd_start;
    for _ in 0..count {
        if !bytes.is_at(pos, &CD_SIG) {
            break;
        }
        let (Some(flags), Some(crc), Some(csize), Some(nl), Some(el), Some(cl), Some(lho)) = (
            le16(pos + 8),
            le32(pos + 16),
            le32(pos + 20),
            le16(pos + 28),
            le16(pos + 30),
            le16(pos + 32),
            le32(pos + 42),
        ) else {
            break;
        };
        let (nl, el, cl) = (nl as usize, el as usize, cl as usize);
        let Some(name) = bytes.get(pos + 46..pos + 46 + nl) else {
            break;
        };
        let name = String::from_utf8_lossy(&name).into_owned();
        pos += 46 + nl + el + cl;
        if lho == u32::MAX {
            continue;
        }
        let local = lho as usize + shift;
        if !bytes.is_at(local, &LH_SIG) {
            out.push((name, ZipFault::NoLocalHeader));
            continue;
        }
        if flags & 0x0008 == 0 || csize == u32::MAX {
            continue;
        }
        let (Some(lnl), Some(lel)) = (le16(local + 26), le16(local + 28)) else {
            continue;
        };
        let end = local + 30 + lnl as usize + lel as usize + csize as usize;
        let crc = crc.to_le_bytes();
        let signed = bytes.is_at(end, &DD_SIG) && bytes.is_at(end + 4, &crc);
        let unsigned = bytes.is_at(end, &crc);
        if !signed && !unsigned {
            out.push((name, ZipFault::MissingDataDescriptor));
        }
    }
    out
}

/// Where a book's bytes are. A file stays on disk and is read as the checks
/// ask, so a book costs the memory of what is looked at, not of its images,
/// audio and fonts.
pub(crate) enum Source {
    Memory(Cursor<Vec<u8>>),
    File(BufReader<File>, Watch),
    Directory(BufReader<Unpacked>, Watch),
}

/// Tells a book that is broken from one that could not be read: a disk that
/// is unplugged, or a file rewritten while the checks run, must end as an
/// I/O error and not as findings about the book.
#[derive(Clone)]
pub(crate) struct Watch {
    files: Arc<Vec<(Watched, State)>>,
    failed: Arc<Mutex<Option<std::io::Error>>>,
}

/// A file's length and when it was last written.
type State = (u64, Option<SystemTime>);

enum Watched {
    Open(File),
    Path(PathBuf),
}

impl Watched {
    fn state(&self) -> std::io::Result<State> {
        let m = match self {
            Watched::Open(file) => file.metadata()?,
            Watched::Path(path) => std::fs::metadata(path)?,
        };
        Ok((m.len(), m.modified().ok()))
    }
}

impl Watch {
    fn new(files: impl Iterator<Item = Watched>) -> std::io::Result<Watch> {
        let files = files.map(|f| f.state().map(|state| (f, state)));
        Ok(Watch {
            files: Arc::new(files.collect::<std::io::Result<_>>()?),
            failed: Arc::default(),
        })
    }

    /// Keep the first error the operating system gave. A read past the end
    /// or a seek before the start is the archive's own fault and has no
    /// error number, or is `InvalidInput`.
    fn note<T>(&self, result: std::io::Result<T>) -> std::io::Result<T> {
        if let Err(e) = &result
            && let Some(code) = e.raw_os_error()
            && e.kind() != std::io::ErrorKind::InvalidInput
            && let Ok(mut failed) = self.failed.lock()
        {
            failed.get_or_insert_with(|| std::io::Error::from_raw_os_error(code));
        }
        result
    }

    /// Asked once the checks are done.
    pub(crate) fn finish(&self) -> std::io::Result<()> {
        if let Some(e) = self.failed.lock().ok().and_then(|mut f| f.take()) {
            return Err(e);
        }
        for (file, before) in self.files.iter() {
            if file.state()? != *before {
                return Err(std::io::Error::other(
                    "the file was changed while it was being checked",
                ));
            }
        }
        Ok(())
    }
}

impl Source {
    /// `None` for a book held in memory, which nothing can change.
    pub(crate) fn watch(&self) -> Option<Watch> {
        match self {
            Source::Memory(_) => None,
            Source::File(_, watch) | Source::Directory(_, watch) => Some(watch.clone()),
        }
    }

    /// A book on disk. What cannot be sought in (a pipe, `/dev/stdin`) is
    /// read whole.
    pub(crate) fn open(path: &Path) -> std::io::Result<Source> {
        let mut file = File::open(path)?;
        if file.metadata()?.is_file() {
            let watch = Watch::new(std::iter::once(Watched::Open(file.try_clone()?)))?;
            return Ok(Source::File(BufReader::new(file), watch));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Source::Memory(Cursor::new(bytes)))
    }

    /// An unpacked book; see [`crate::unpacked`].
    pub(crate) fn open_directory(root: &Path, undeclared: Undeclared) -> std::io::Result<Source> {
        Source::of_directory(Unpacked::open(root, undeclared)?)
    }

    pub(crate) fn of_directory(book: Unpacked) -> std::io::Result<Source> {
        let watch = Watch::new(book.files().map(|p| Watched::Path(p.to_path_buf())))?;
        Ok(Source::Directory(BufReader::new(book), watch))
    }

    /// The files of a directory that were left out, by name.
    pub(crate) fn skipped(&self) -> &[String] {
        match self {
            Source::Directory(d, _) => d.get_ref().skipped(),
            _ => &[],
        }
    }

    fn raw(&mut self) -> Raw<'_> {
        match self {
            Source::Memory(c) => Raw::Memory(c.get_ref()),
            Source::File(f, watch) => {
                let len = watch.files.first().map_or(0, |(_, state)| state.0);
                Raw::file(f.get_mut(), len, watch)
            }
            Source::Directory(d, watch) => {
                let len = d.get_ref().len();
                Raw::file(d.get_mut(), len, watch)
            }
        }
    }
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Source::Memory(c) => c.read(buf),
            Source::File(f, watch) => watch.note(f.read(buf)),
            Source::Directory(d, watch) => watch.note(d.read(buf)),
        }
    }
}

impl Seek for Source {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            Source::Memory(c) => c.seek(pos),
            Source::File(f, watch) => watch.note(f.seek(pos)),
            Source::Directory(d, watch) => watch.note(d.seek(pos)),
        }
    }
}

/// The archive's raw bytes, for the scans zip has no answer to. Of a file,
/// the end is held (the end record and the central directory), and the rest
/// is read where a scan looks: 30 bytes or fewer per entry.
pub(crate) enum Raw<'a> {
    Memory(&'a [u8]),
    File {
        file: RefCell<&'a mut dyn ReadSeek>,
        watch: &'a Watch,
        len: usize,
        tail_at: usize,
        tail: Vec<u8>,
    },
}

pub(crate) trait ReadSeek: Read + Seek {}

impl<T: Read + Seek> ReadSeek for T {}

impl<'a> Raw<'a> {
    fn file(file: &'a mut dyn ReadSeek, len: u64, watch: &'a Watch) -> Raw<'a> {
        let len = len as usize;
        let mut raw = Raw::File {
            file: RefCell::new(file),
            watch,
            len,
            tail_at: len,
            tail: Vec::new(),
        };
        raw.hold_from(len.saturating_sub(22 + 65535));
        // The central directory ends where the end record starts.
        let end = raw.from(raw.len().saturating_sub(22 + 65535));
        let directory = end
            .windows(4)
            .rposition(|w| w == b"PK\x05\x06")
            .and_then(|p| {
                let size = end.get(p + 12..p + 16)?;
                let size = u32::from_le_bytes([size[0], size[1], size[2], size[3]]) as usize;
                (len - end.len() + p).checked_sub(size)
            });
        drop(end);
        if let Some(at) = directory {
            raw.hold_from(at);
        }
        raw
    }

    fn hold_from(&mut self, at: usize) {
        let held = self.get(at..self.len()).map(Cow::into_owned);
        if let (Raw::File { tail_at, tail, .. }, Some(held)) = (self, held)
            && at < *tail_at
        {
            (*tail_at, *tail) = (at, held);
        }
    }

    fn len(&self) -> usize {
        match self {
            Raw::Memory(b) => b.len(),
            Raw::File { len, .. } => *len,
        }
    }

    fn get(&self, r: Range<usize>) -> Option<Cow<'_, [u8]>> {
        match self {
            Raw::Memory(b) => b.get(r).map(Cow::Borrowed),
            Raw::File {
                file,
                watch,
                len,
                tail_at,
                tail,
            } => {
                if r.start > r.end || r.end > *len {
                    return None;
                }
                if r.start >= *tail_at {
                    return tail
                        .get(r.start - tail_at..r.end - tail_at)
                        .map(Cow::Borrowed);
                }
                let mut file = file.borrow_mut();
                let mut buf = vec![0; r.len()];
                watch
                    .note(file.seek(SeekFrom::Start(r.start as u64)))
                    .ok()?;
                watch.note(file.read_exact(&mut buf)).ok()?;
                Some(Cow::Owned(buf))
            }
        }
    }

    fn is_at(&self, at: usize, sig: &[u8]) -> bool {
        self.get(at..at + sig.len()).is_some_and(|b| *b == *sig)
    }

    fn from(&self, at: usize) -> Cow<'_, [u8]> {
        self.get(at..self.len()).unwrap_or_default()
    }

    fn head(&self, n: usize) -> Cow<'_, [u8]> {
        self.get(0..n.min(self.len())).unwrap_or_default()
    }
}

/// An opened EPUB container.
pub struct Ocf {
    archive: ZipArchive<Source>,
    /// All entry names, in archive order.
    pub names: Vec<String>,
    /// Files of an unpacked book that were left out, since no manifest lists
    /// them. They exist, so a reference to one is undeclared and not missing;
    /// nothing else is asked of them.
    pub(crate) skipped: Vec<String>,
    /// File-name findings only EPUB 3.3 makes, held until the version is
    /// known and reported by [`check_epub3_names`].
    epub3_names: Vec<Epub3Name>,
    /// Entries [`Ocf::read`] refused for exceeding [`MAX_ENTRY_BYTES`],
    /// drained by [`check_resource_limits`] at the end of the run.
    oversized: Vec<String>,
    /// Entries that exist but could not be inflated, with the decoder's
    /// error, reported by [`check_resource_limits`] as PKG-008.
    unreadable: Vec<(String, String)>,
    /// Entries whose central directory header points at no local file
    /// header (SPEC-008), held to the end of the run: an entry that could
    /// not be read is PKG-008 there, which already says the structure is
    /// broken, so SPEC-008 is reported only when nothing drew PKG-008. That
    /// leaves the entries no reader complained about, such as a `mimetype`
    /// whose read failure epubcheck ignores.
    missing_local_headers: Vec<String>,
    /// Bytes read so far from distinct entries, against [`MAX_BOOK_BYTES`].
    read_total: u64,
    /// Entries already charged to `read_total`; reading one again is free.
    charged: std::collections::HashSet<String>,
    /// Entries [`Ocf::read`] refused because the book had used up
    /// [`MAX_BOOK_BYTES`], reported by [`check_resource_limits`].
    over_budget: Vec<String>,
    /// The budget itself: [`MAX_BOOK_BYTES`], held here so a test can make
    /// it small instead of inflating hundreds of MiB.
    book_budget: u64,
    /// Entries already inflated, so reading one again is a copy rather than
    /// a second decompression. See [`MAX_READ_CACHE_BYTES`].
    read_cache: ReadCache,
    /// Container paths named by a `<CipherReference>` in
    /// `META-INF/encryption.xml`, filled in by [`check_encryption`].
    encrypted: std::collections::HashSet<String>,
    /// The subset of `encrypted` that no file may be: reported once as
    /// SPEC-001 by [`check_encryption`], so the PKG-026 check in `opf.rs`
    /// does not report the same `CipherReference` a second time.
    pub(crate) encrypted_forbidden: std::collections::HashSet<String>,
    /// While set, every read answers `None` without touching the archive or
    /// the budget. Set for the package-only pass over a malformed package
    /// document's well-formed prefix (`opf::check`), which must ask what the
    /// package says without opening a single resource: epubcheck never gets
    /// that far, and a read there would spend this book's budget on files
    /// nothing else asked for.
    reads_suspended: bool,
    /// The first entry is `mimetype` and is not stored, for
    /// [`check_mimetype_stored`].
    mimetype_compressed: bool,
}

impl Ocf {
    /// Whether this container path is declared encrypted.
    ///
    /// Normalized on both sides. The set is built from `encryption.xml`'s
    /// `URI` attributes and asked with the name the zip's central directory
    /// carries, and those two are not required to agree byte for byte: a
    /// container written on macOS can hold a *decomposed* filename while the
    /// document that names it writes the *precomposed* one. Comparing raw
    /// would have failed open — the resource would simply have been parsed as
    /// its declared type again, which is the bug this set exists to stop, and
    /// it would have failed only for non-ASCII names, so nothing on the shelf
    /// or in the corpus would have shown it.
    pub fn is_encrypted(&self, name: &str) -> bool {
        self.encrypted.contains(&crate::opf::nfc(name))
    }

    /// Read an entry **only if its bytes are meant to be examined**.
    ///
    /// An obfuscated or encrypted resource is ciphertext: parsing it as
    /// XHTML, CSS or a PNG produces findings about the encryption, not about
    /// the book. epubcheck says so and means it — `RSC-004: its content will
    /// not be checked` — and we said the same thing and then checked anyway.
    ///
    /// Reported by Doitsu on MobileRead with an obfuscation test book: 15
    /// findings, including **ten fatals**, on five encrypted files. The fatals
    /// were the worst of it, because a fatal drops the rest of that document's
    /// findings, so the false positives were also hiding real ones.
    ///
    /// The rule is about *content*, not about the resource: an encrypted font
    /// is still subject to OPF-097, PKG-026 and the rest, exactly as in
    /// epubcheck's own output for that book. So this is a separate method
    /// rather than a filter inside [`Ocf::read`] — the encryption checks
    /// themselves have to read these entries.
    /// Run `f` with every read answering `None`; see `reads_suspended`.
    pub(crate) fn without_reads<T>(&mut self, f: impl FnOnce(&mut Ocf) -> T) -> T {
        let was = std::mem::replace(&mut self.reads_suspended, true);
        let out = f(self);
        self.reads_suspended = was;
        out
    }

    pub(crate) fn read_content(&mut self, name: &str) -> Option<Arc<Vec<u8>>> {
        if self.is_encrypted(name) {
            return None;
        }
        self.read_shared(name)
    }

    /// The first `n` bytes of an entry, for a check that decides from a
    /// signature: an image's magic number, a font's first four bytes.
    /// Encrypted entries are refused exactly as [`Ocf::read_content`] does.
    ///
    /// Not subject to [`MAX_ENTRY_BYTES`], because nothing past `n` is read.
    /// That limit exists for the resources this crate *parses*; applying it
    /// to a signature check made a 70 MB PNG an `ERROR LIM-001` and the book
    /// INVALID, while EPUBCheck 5.4.0 reported it valid. The image check
    /// needs twelve bytes and was inflating the whole entry to get them.
    pub(crate) fn read_head_content(&mut self, name: &str, n: u64) -> Option<Vec<u8>> {
        if self.reads_suspended || self.is_encrypted(name) {
            return None;
        }
        self.inflate(name, n)
    }

    /// Up to `limit` inflated bytes of an entry, or `None` when there is no
    /// such entry or it cannot be inflated. An entry that exists and fails
    /// is recorded in `unreadable`, never passed over: a bare `None` reads
    /// as "absent" at every call site, so a corrupt chapter went unchecked
    /// and a book with errors in it reported VALID.
    ///
    /// The CRC is not checked. epubcheck reads through Java's `ZipFile`,
    /// which does not check it either, so a wrong CRC alone draws nothing
    /// there. Checking it here made a valid book FATAL.
    fn inflate(&mut self, name: &str, limit: u64) -> Option<Vec<u8>> {
        if self.is_unreadable(name) {
            return None;
        }
        let index = self.archive.index_for_name(name)?;
        let read = self.inflate_index(index, limit);
        match read {
            Ok(buf) => Some(buf),
            Err(e) => {
                self.unreadable.push((name.to_string(), e));
                None
            }
        }
    }

    /// Stored and deflated entries are read from their raw bytes and
    /// inflated here, bounded by `limit` alone. zip 9 bounds every archive
    /// read by the uncompressed size the header declares (zip-rs/zip2#1022)
    /// and has no option to turn that off, so an entry holding more than its
    /// header says became a read error, where epubcheck (Java's `ZipFile`)
    /// and zip 8 read it whole. The CRC is not checked, as in epubcheck.
    /// Anything else — another method, an encrypted entry — goes through
    /// zip's own reader, which refuses it as before.
    fn inflate_index(&mut self, index: usize, limit: u64) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        let raw = self
            .archive
            .by_index_raw(index)
            .map_err(|e| e.to_string())?;
        // The size the header gives saves growing the buffer step by step.
        // It is only a hint: deflate cannot shrink a file to less than a
        // thousandth, so a header that lies reserves little.
        let hint = raw
            .size()
            .min(limit)
            .min(raw.compressed_size().saturating_mul(1032));
        buf.reserve_exact(usize::try_from(hint).unwrap_or(0));
        if !raw.encrypted() {
            let method = raw.compression();
            if method == zip::CompressionMethod::Stored {
                raw.take(limit)
                    .read_to_end(&mut buf)
                    .map_err(|e| e.to_string())?;
                return Ok(buf);
            }
            if method == zip::CompressionMethod::Deflated {
                flate2::read::DeflateDecoder::new(raw)
                    .take(limit)
                    .read_to_end(&mut buf)
                    .map_err(|e| e.to_string())?;
                return Ok(buf);
            }
        }
        drop(raw);
        let options = zip::ZipReadOptions::new().ignore_crc32(true);
        let f = self
            .archive
            .by_index_with_options(index, options)
            .map_err(|e| e.to_string())?;
        f.take(limit)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        Ok(buf)
    }

    /// Whether an entry exists but could not be inflated.
    pub(crate) fn is_unreadable(&self, name: &str) -> bool {
        self.unreadable.iter().any(|(n, _)| n == name)
    }

    /// Take an unreadable entry off the PKG-008 list, for a check that
    /// reports it under its own id: epubcheck's `BitmapChecker` reports an
    /// image it cannot read as PKG-021, not PKG-008.
    pub(crate) fn claim_unreadable(&mut self, name: &str) -> bool {
        let before = self.unreadable.len();
        self.unreadable.retain(|(n, _)| n != name);
        self.unreadable.len() != before
    }
}

/// How much of an entry a signature check reads: more than the longest
/// signature matched (WebP's twelve bytes), with room to spare.
pub(crate) const SIGNATURE_BYTES: u64 = 64;

/// The most bytes [`Ocf::read`] will materialise for one container entry.
///
/// A bare `read_to_end` on a compressed entry is bounded by the *inflated*
/// size, not the file's: deflate reaches ~1000:1, so a 400 KB EPUB drove
/// 1.3 GB of peak RSS here and still reported VALID. Capping the read
/// bounds that regardless of what the entry's header claims, so a header
/// lying about its uncompressed size cannot widen it either - which is why
/// the cap lives on the read rather than on the central directory.
///
/// 64 MiB against a measured worst case of **2.1 MB** (largest single entry
/// across the 65-book local shelf; the largest whole book inflates to
/// 82 MB), so real books have ~30x headroom on their biggest resource.
pub(crate) const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

/// How many inflated bytes [`Ocf::read`] keeps, so that an entry read again
/// is copied rather than decompressed again.
///
/// The checks ask for the same entry many times: on the shelf, one book's 413
/// entries were read 4,777 times, its stylesheets about 400 times each, once
/// per chapter that links them, and decompression was 15% of the whole run.
/// What is read again soon is a chapter's own file and the style sheets, so
/// the entries read last are kept and the rest let go. It was 64 MiB and kept
/// every book whole: a textbook with 25 MB of markup took 94 MB, against 76
/// at 4 MiB, in the same time (2026-12-27).
pub(crate) const MAX_READ_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The entries read last, up to [`MAX_READ_CACHE_BYTES`]. The newest is kept
/// whatever its size.
#[derive(Default)]
struct ReadCache {
    /// Each entry's bytes, and when it was last asked for.
    entries: HashMap<String, (Arc<Vec<u8>>, u64)>,
    /// The same, oldest first.
    by_age: BTreeMap<u64, String>,
    clock: u64,
    bytes: usize,
}

impl ReadCache {
    fn get(&mut self, name: &str) -> Option<Arc<Vec<u8>>> {
        let (bytes, used) = self.entries.get_mut(name)?;
        self.clock += 1;
        if let Some(name) = self.by_age.remove(used) {
            self.by_age.insert(self.clock, name);
        }
        *used = self.clock;
        Some(bytes.clone())
    }

    /// `name` is not in the cache.
    fn insert(&mut self, name: &str, bytes: Arc<Vec<u8>>) {
        self.bytes += bytes.len();
        while self.bytes > MAX_READ_CACHE_BYTES
            && let Some((_, oldest)) = self.by_age.pop_first()
        {
            if let Some((gone, _)) = self.entries.remove(&oldest) {
                self.bytes -= gone.len();
            }
        }
        self.clock += 1;
        self.by_age.insert(self.clock, name.to_string());
        self.entries.insert(name.to_string(), (bytes, self.clock));
    }
}

/// How many bytes [`Ocf::read`] inflates for one publication, summed over
/// distinct entries. Past it, an entry not yet read is refused and reported
/// as LIM-002.
///
/// The entry cap bounds one resource; nothing bounded their number. Time
/// is spent per byte of markup, so a container of many capped chapters,
/// each a few hundred KB deflated, validated for as long as it had chapters.
/// 256 MiB against a measured worst case on the 474-book shelf of
/// **25.5 MB** read by one book (a mathematics textbook), ~10x.
///
/// The check is made before an entry is read, so the last entry admitted may
/// carry the total past the limit by up to [`MAX_ENTRY_BYTES`].
pub(crate) const MAX_BOOK_BYTES: u64 = 256 * 1024 * 1024;

impl Ocf {
    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// Read a member's bytes (decompressing as needed), up to an internal
    /// per-entry cap; an entry over it reads as `None` and is reported by
    /// `check_resource_limits` rather than materialised.
    pub fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        self.read_shared(name).map(|b| b.to_vec())
    }

    /// [`Ocf::read`] without a copy: the cache's own bytes.
    pub(crate) fn read_shared(&mut self, name: &str) -> Option<Arc<Vec<u8>>> {
        if self.reads_suspended {
            return None;
        }
        // Already known to be over the cap: the answer cannot change, and
        // asking again would inflate another 64 MiB to learn it (a stylesheet
        // is read from two places, so every oversized one cost that twice).
        if self.oversized.iter().any(|n| n == name) {
            return None;
        }
        // The book's budget is charged once per entry, on its first read, so
        // an entry read from several places costs once, and an entry already
        // read stays readable after the budget runs out: refusing it on a
        // second read would leave two checks disagreeing about one file.
        let first_read = !self.charged.contains(name);
        if first_read && self.read_total > self.book_budget {
            // Only an entry that exists was refused. Checks also ask for
            // optional files (`META-INF/encryption.xml`); naming one of those
            // as "not checked" would be a false statement about the book.
            if self.has(name) && !self.over_budget.iter().any(|n| n == name) {
                self.over_budget.push(name.to_string());
            }
            return None;
        }
        if let Some(bytes) = self.read_cache.get(name) {
            return Some(bytes);
        }
        // One byte past the cap: reading *more* than it is what separates an
        // oversized entry from one that happens to end exactly on it.
        let buf = self.inflate(name, MAX_ENTRY_BYTES + 1)?;
        if buf.len() as u64 > MAX_ENTRY_BYTES {
            // Never a silent skip. Returning a bare `None` here would be
            // indistinguishable from "resource absent" at all ~25 call
            // sites, and a book with real errors would report clean - the
            // exact failure the 0.7.12-0.7.14 audit kept finding. The name
            // is recorded instead and reported once, by name, at the end.
            if !self.oversized.iter().any(|n| n == name) {
                self.oversized.push(name.to_string());
            }
            return None;
        }
        if first_read {
            self.read_total += buf.len() as u64;
            self.charged.insert(name.to_string());
        }
        let buf = Arc::new(buf);
        self.read_cache.insert(name, buf.clone());
        Some(buf)
    }
}

/// Report every entry [`Ocf::read`] refused for exceeding
/// [`MAX_ENTRY_BYTES`]. Called once per run, after the checks, so a
/// resource read from several places is still reported once.
/// PKG-007 for a compressed `mimetype`. EPUB 3.3 § 4.3.3: "EPUB creators MUST
/// NOT compress or encrypt the `mimetype` file" (OCF 2.0.1 says the same).
/// epubcheck 5.4.0 never asks: it compares the inflated contents only. This
/// was NEXT-016 behind `--advisory` from 0.29.0; the spec decides the verdict
/// since 2026-11-08, so it is an error again, under the id whose own message
/// names the fault. The rule key is unchanged.
/// A file-name finding only EPUB 3.3 makes (see [`check_epub3_names`]).
enum Epub3Name {
    /// PKG-009 for a character OCF 2.0.1 does not forbid.
    ForbiddenChar { segment: String, name: String },
    /// OPF-060 for two names only normalization makes one.
    NormalizationCollision(String),
}

fn report_forbidden_char(segment: &str, name: &str, report: &mut Report) {
    report.push_at_rule(
        PKG_009,
        Severity::Error,
        format!("file name '{segment}' contains a forbidden character"),
        name,
        "ocf.filename.forbidden_char",
        vec![segment.to_string()],
    );
}

fn report_case_fold_collision(name: &str, report: &mut Report) {
    report.push_at_rule(
        OPF_060,
        Severity::Error,
        format!("file name '{name}' collides with another entry after case-folding/normalization"),
        name,
        "ocf.container.case_fold_collision",
        vec![name.to_string()],
    );
}

/// The file-name findings EPUB 3.3 makes and OCF 2.0.1 does not, once the
/// version validated as is known: a forbidden character outside OCF 2.0.1's
/// list (`|`, controls, private use, …) and two names only Unicode
/// normalization makes one (epub-test-books, `epub-2.0.1/ocf/Section3.3`).
/// The same text and keys as the ones reported in both.
pub(crate) fn check_epub3_names(ocf: &Ocf, validated_as_3: bool, report: &mut Report) {
    if !validated_as_3 {
        return;
    }
    for finding in &ocf.epub3_names {
        match finding {
            Epub3Name::ForbiddenChar { segment, name } => {
                report_forbidden_char(segment, name, report)
            }
            Epub3Name::NormalizationCollision(name) => report_case_fold_collision(name, report),
        }
    }
}

pub(crate) fn check_mimetype_stored(ocf: &Ocf, report: &mut Report) {
    if ocf.mimetype_compressed {
        report.push_at_rule(
            PKG_007,
            Severity::Error,
            "the 'mimetype' file is compressed; it must be stored uncompressed",
            "mimetype",
            "ocf.mimetype.not_stored_uncompressed",
            Vec::new(),
        );
    }
}

pub(crate) fn check_resource_limits(ocf: &Ocf, report: &mut Report) {
    // PKG-008, as epubcheck's `XMLParser` reports an `IOException` while
    // parsing. Its CSS checker puts the exception's message in the slot
    // where the others put the path; `params` carries the path for every
    // file here, and the decoder's message goes in the text.
    for (name, error) in &ocf.unreadable {
        report.push_at_rule(
            PKG_008,
            Severity::Fatal,
            format!("file '{name}' could not be read: {error}"),
            name.as_str(),
            "ocf.entry.unreadable",
            vec![name.clone()],
        );
    }
    if ocf.unreadable.is_empty() {
        for name in &ocf.missing_local_headers {
            report.push_at_rule(
                SPEC_008,
                Severity::Error,
                format!("the central directory entry for '{name}' points at no local file header"),
                name.as_str(),
                "ocf.zip.no_local_header",
                vec![name.clone()],
            );
        }
    }
    for name in &ocf.oversized {
        report.push_at_rule(
            LIM_001,
            Severity::Error,
            format!(
                "resource exceeds the {} MiB size limit and was not checked",
                MAX_ENTRY_BYTES / (1024 * 1024)
            ),
            name.clone(),
            "ocf.limits.resource_too_large",
            vec![(MAX_ENTRY_BYTES / (1024 * 1024)).to_string()],
        );
    }
    for name in &ocf.over_budget {
        report.push_at_rule(
            LIM_002,
            Severity::Error,
            format!(
                "the publication's resources exceed the {} MiB it may read in \
                 total, so this one was not checked",
                MAX_BOOK_BYTES / (1024 * 1024)
            ),
            name.clone(),
            "ocf.limits.publication_too_large",
            vec![(MAX_BOOK_BYTES / (1024 * 1024)).to_string()],
        );
    }
}

/// What epubcheck's `OCFZipChecker` says about the file's first 58 bytes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum RawHeader {
    /// PKG-004: long enough, but does not start with `PK`.
    BadSignature,
    /// PKG-006: the first local header does not name `mimetype`.
    NotFirst,
    /// PKG-005: the first local header names `mimetype` with an extra field.
    ExtraField,
}

/// `OCFZipChecker`'s chain on the raw leading bytes, which epubcheck runs on
/// every container, before and apart from opening the archive. Same order,
/// same else-if: the signature, the name length at offset 26, the extra-field
/// length at 28, the name at 30.
///
/// The signature test is `header[0] != 'P' && header[1] != 'K'`, an **and**,
/// so one matching byte falls through to the name checks (#80). A file
/// shorter than 58 bytes is PKG-003, reported by the caller, and gets none
/// of these.
fn judge_raw_header(bytes: &Raw) -> Option<RawHeader> {
    let h = bytes.get(0..58)?;
    if h[0] != b'P' && h[1] != b'K' {
        return Some(RawHeader::BadSignature);
    }
    let name_len = u16::from_le_bytes([h[26], h[27]]);
    let extra_len = u16::from_le_bytes([h[28], h[29]]);
    if name_len != 8 {
        Some(RawHeader::NotFirst)
    } else if extra_len != 0 {
        Some(RawHeader::ExtraField)
    } else if &h[30..38] != b"mimetype" {
        Some(RawHeader::NotFirst)
    } else {
        None
    }
}

fn report_raw_header(finding: RawHeader, report: &mut Report) {
    match finding {
        RawHeader::BadSignature => report.push_rule(
            PKG_004,
            Severity::Fatal,
            "Not a valid EPUB container (corrupted ZIP header)",
            "ocf.zip.corrupt_header",
            vec![],
        ),
        RawHeader::NotFirst => report.push_rule(
            PKG_006,
            Severity::Error,
            "The 'mimetype' file must be the first entry in the EPUB ZIP",
            "ocf.mimetype.not_first_entry",
            Vec::new(),
        ),
        RawHeader::ExtraField => report.push_rule(
            PKG_005,
            Severity::Error,
            "The 'mimetype' entry's ZIP header must not have an extra field",
            "ocf.mimetype.extra_field",
            vec![],
        ),
    }
}

/// Why Java's `ZipFile`, which epubcheck opens every book with, refuses the
/// archive's end record, or `None` when it accepts it or when the question
/// is left to zip.
///
/// The two readers choose the end record differently. Java takes the last
/// `PK\5\6` within reach of the end whose comment length ends exactly at the
/// end of the file, or, failing that, whose central directory and first
/// local header carry their signatures. It then refuses the archive if that
/// record is inconsistent. zip passes over such a record to an earlier one
/// that works (GHSA-wjr6-mhvj-cjvm, still so in 9.1.3), so a book with a
/// broken end record appended was VALID here and FATAL PKG-008 there.
///
/// This follows OpenJDK 26's `ZipFile.Source.findEND` and the end-record
/// checks at the top of `initCEN`, read from its source; the logic has been
/// stable for many releases, but other JDKs were not measured. A ZIP64
/// locator ahead of the record is left to zip. The central directory itself
/// goes to [`java_central_directory_error`].
fn java_end_header_error(bytes: &Raw) -> Option<String> {
    const ENDHDR: usize = 22;
    const CENHDR: u64 = 46;
    let sig_at = |pos: u64, sig: &[u8; 4]| {
        usize::try_from(pos)
            .ok()
            .and_then(|p| bytes.get(p..p.checked_add(4)?))
            .is_some_and(|b| *b == sig[..])
    };
    let len = bytes.len();
    if len < ENDHDR {
        return None;
    }
    let lowest = len.saturating_sub(0xFFFF + ENDHDR);
    for pos in (lowest..=len - ENDHDR).rev() {
        let end = bytes.get(pos..pos + ENDHDR)?;
        if end[..4] != *b"PK\x05\x06" {
            continue;
        }
        let total = u64::from(u16::from_le_bytes([end[10], end[11]]));
        let cen_len = u64::from(u32::from_le_bytes([end[12], end[13], end[14], end[15]]));
        let cen_off = u64::from(u32::from_le_bytes([end[16], end[17], end[18], end[19]]));
        let comment_len = usize::from(u16::from_le_bytes([end[20], end[21]]));
        let end_pos = pos as u64;
        if pos + ENDHDR + comment_len != len {
            // Java's second chance for a record whose comment does not reach
            // the end: both signatures where the record says.
            let found = end_pos
                .checked_sub(cen_len)
                .and_then(|cen| Some((cen, cen.checked_sub(cen_off)?)))
                .is_some_and(|(cen, loc)| sig_at(cen, b"PK\x01\x02") && sig_at(loc, b"PK\x03\x04"));
            if !found {
                continue;
            }
        }
        if pos >= 20 && bytes.is_at(pos - 20, b"PK\x06\x07") {
            return None;
        }
        if end_pos == 0 {
            return None;
        }
        if cen_len > end_pos {
            return Some("invalid END header (bad central directory size)".to_string());
        }
        if end_pos - cen_len < cen_off {
            return Some("invalid END header (bad central directory offset)".to_string());
        }
        if total > cen_len / CENHDR {
            return Some("invalid END header (total entries count too large)".to_string());
        }
        let cen = (end_pos - cen_len) as usize..end_pos as usize;
        return java_central_directory_error(&bytes.get(cen)?);
    }
    Some("zip END header not found".to_string())
}

/// What Java's `ZipFile` says about a central directory, if it refuses it, in
/// its own words: `OCFChecker` tells PKG-027 from PKG-008 by the message, and
/// only `invalid CEN header`, in lower case, is PKG-027.
///
/// zip reads an encrypted entry, a comment that is not UTF-8 and more besides,
/// and refuses others for its own reasons, so a book could be VALID here and
/// FATAL there. This follows `Source.initCEN`, `checkAndAddEntry` and
/// `checkExtraFields` in OpenJDK 26, read from the source and measured on 27.
/// Older JDKs may check less, and were not measured. epubcheck opens the
/// archive as UTF-8 (`OCFZipResources`), so names and comments are UTF-8
/// whatever the entry's flag says.
fn java_central_directory_error(cen: &[u8]) -> Option<String> {
    const CENHDR: usize = 46;
    const ZIP64_MAGIC: u32 = 0xFFFF_FFFF;
    const ZIP64_MAGIC_COUNT: u16 = 0xFFFF;
    let u16_at = |p: usize| u16::from_le_bytes([cen[p], cen[p + 1]]);
    let u32_at = |p: usize| u32::from_le_bytes([cen[p], cen[p + 1], cen[p + 2], cen[p + 3]]);
    let mut pos = 0;
    while pos + CENHDR <= cen.len() {
        if cen[pos..pos + 4] != *b"PK\x01\x02" {
            return Some("invalid CEN header (bad signature)".to_string());
        }
        if u16_at(pos + 8) & 1 != 0 {
            return Some("invalid CEN header (encrypted entry)".to_string());
        }
        let method = u16_at(pos + 10);
        if method != 0 && method != 8 {
            return Some(format!(
                "invalid CEN header (bad compression method: {method})"
            ));
        }
        let (name_len, extra_len, comment_len) = (
            usize::from(u16_at(pos + 28)),
            usize::from(u16_at(pos + 30)),
            usize::from(u16_at(pos + 32)),
        );
        let header_size = CENHDR + name_len + extra_len + comment_len;
        if header_size > 0xFFFF || pos + header_size > cen.len() {
            return Some("invalid CEN header (bad header size)".to_string());
        }
        let (csize, size, disk, offset) = (
            u32_at(pos + 20),
            u32_at(pos + 24),
            u16_at(pos + 34),
            u32_at(pos + 42),
        );
        let needs_zip64 = csize == ZIP64_MAGIC
            || size == ZIP64_MAGIC
            || offset == ZIP64_MAGIC
            || disk == ZIP64_MAGIC_COUNT;
        let name_at = pos + CENHDR;
        let extra_at = name_at + name_len;
        if extra_len == 0 && needs_zip64 {
            return Some("Invalid CEN header (invalid zip64 extra len size)".to_string());
        }
        let extra_end = extra_at + extra_len;
        let mut at = extra_at;
        while at + 4 <= extra_end {
            let (tag, block) = (u16_at(at), usize::from(u16_at(at + 2)));
            at += 4;
            if at + block > extra_end {
                return Some(format!(
                    "Invalid CEN header (invalid extra data field size for tag: 0x{tag:04x} at {pos})"
                ));
            }
            if tag == 1 {
                let expected = usize::from(csize == ZIP64_MAGIC) * 8
                    + usize::from(size == ZIP64_MAGIC) * 8
                    + usize::from(offset == ZIP64_MAGIC) * 8
                    + usize::from(disk == ZIP64_MAGIC_COUNT) * 4;
                if (block == 0 && needs_zip64) || (block != 0 && block != expected) {
                    return Some(
                        "Invalid CEN header (invalid zip64 extra data field size)".to_string(),
                    );
                }
                // Only the sign is left to judge, and the size was just proved
                // to cover each field that is present.
                if block != 0 {
                    let mut value = at;
                    for (field, label) in [
                        (size, "size"),
                        (csize, "compressed size"),
                        (offset, "LOC OFFSET"),
                    ] {
                        if field == ZIP64_MAGIC {
                            if cen[value + 7] & 0x80 != 0 {
                                return Some(format!("Invalid zip64 extra block {label} value"));
                            }
                            value += 8;
                        }
                    }
                }
            }
            at += block;
        }
        let comment_at = extra_end;
        if std::str::from_utf8(&cen[name_at..extra_at]).is_err()
            || std::str::from_utf8(&cen[comment_at..comment_at + comment_len]).is_err()
        {
            return Some("invalid CEN header (bad entry name or comment)".to_string());
        }
        pos += header_size;
    }
    (pos != cen.len()).then(|| "invalid CEN header (bad header size)".to_string())
}

/// Open the ZIP and run the OCF `mimetype` checks (PKG-003/005/006/007/008).
/// Returns `None` only when the bytes are not a usable ZIP at all - a
/// fatal condition, so nothing else is checked (confirmed via real
/// fixtures pairing PKG-008 alone with "no other errors or warnings").
pub fn open(bytes: Vec<u8>, report: &mut Report) -> Option<Ocf> {
    open_source(Source::Memory(Cursor::new(bytes)), report)
}

/// [`open`] for a book wherever it is.
pub(crate) fn open_source(mut source: Source, report: &mut Report) -> Option<Ocf> {
    let skipped = source.skipped().to_vec();
    let bytes = source.raw();
    // PKG-003: epubcheck's `OCFZipChecker` reads a **58-byte** header and
    // reports this when the file cannot fill it - so it covers any container
    // shorter than that, not only an empty one, which is all we had (#80).
    // 58 rather than 30 because the check reaches past the local file header
    // to the `mimetype` name at offset 30; an earlier comment in this file
    // said 30 and that misreading is what made the two tools look
    // inconsistent when they were not.
    if bytes.len() < 58 {
        let n = bytes.len();
        report.push_rule(
            PKG_003,
            Severity::Error,
            if n == 0 {
                "the EPUB file is empty".to_string()
            } else {
                format!("the EPUB file is too short to hold a ZIP header ({n} bytes)")
            },
            "ocf.zip.too_short",
            if n == 0 { vec![] } else { vec![n.to_string()] },
        );
    }
    if bytes.len() == 0 {
        report.push_rule(
            PKG_008,
            Severity::Fatal,
            "the zip file is empty",
            "ocf.container.empty_zip",
            Vec::new(),
        );
        return None;
    }
    // If the bytes are actually a recognizable *other* file format (e.g. a
    // plain image mistakenly given an `.epub` extension), that's a more
    // specific defect (a corrupted/wrong ZIP header) than a merely
    // truncated or otherwise-malformed ZIP - confirmed via a real fixture
    // expecting *both* PKG-004 and PKG-008 together, vs. others (a
    // generic truncated archive with no recognizable format) expecting
    // PKG-008 alone.
    let looks_like_other_format =
        crate::image::sniff_image_type(&bytes.head(SIGNATURE_BYTES as usize)).is_some();
    // The `zip` crate's own `ZipArchive` de-duplicates entries sharing a
    // name into a single slot internally (a later central-directory record
    // silently overwrites an earlier one in its IndexMap), so its own
    // entry list can never expose a genuine duplicate-name defect -
    // confirmed via a real fixture with 6 central-directory records but
    // `ZipArchive::len()` reporting only 5. Scanned manually here, on the
    // raw bytes, before they're moved into the archive reader.
    let duplicate_entry_name = find_exact_duplicate_entry(&bytes);
    let version_needed = bad_version_needed(&bytes);
    let structure_faults = zip_structure_faults(&bytes);
    let raw_header = judge_raw_header(&bytes);
    // Java's reader is asked first: where it and zip choose different
    // end records, epubcheck has already refused the archive.
    let java = java_end_header_error(&bytes);
    drop(bytes);
    let opened = match java {
        Some(e) => Err(e),
        None => ZipArchive::new(source).map_err(|e| e.to_string()),
    };
    let mut archive = match opened {
        Ok(a) => a,
        Err(e) => {
            // The image sniff is a second route to PKG-004 here: a file that
            // *is* a recognisable other format still gets it even if its
            // first two bytes happen to be `PK` (#80).
            if looks_like_other_format && raw_header != Some(RawHeader::BadSignature) {
                report_raw_header(RawHeader::BadSignature, report);
            } else if let Some(finding) = raw_header {
                report_raw_header(finding, report);
            }
            // `OCFChecker.checkContainerStructure` tells the two apart by the
            // exception's message.
            if e.starts_with("invalid CEN header") {
                report.push_rule(
                    PKG_027,
                    Severity::Fatal,
                    format!("could not read the ZIP central directory: {e}"),
                    "ocf.container.invalid_central_directory",
                    vec![e.clone()],
                );
                return None;
            }
            report.push_rule(
                PKG_008,
                Severity::Fatal,
                format!("could not open zip file: {e}"),
                "ocf.container.unreadable_zip",
                vec![e.to_string()],
            );
            return None;
        }
    };

    if let Some(name) = duplicate_entry_name {
        report.push_at_rule(
            OPF_060,
            Severity::Error,
            format!("file name '{name}' is used by more than one ZIP entry"),
            name.as_str(),
            "ocf.container.exact_duplicate_entry",
            vec![name.clone()],
        );
    }

    for (name, v) in version_needed {
        report.push_at_rule(
            SPEC_004,
            Severity::Error,
            format!(
                "the local file header of '{name}' gives \"version needed to extract\" as {v}; it must be 10, 20 or 45"
            ),
            name.as_str(),
            "ocf.zip.version_needed",
            vec![name.clone(), v.to_string()],
        );
    }

    let mut missing_local_headers = Vec::new();
    for (name, fault) in structure_faults {
        match fault {
            ZipFault::NoLocalHeader => missing_local_headers.push(name),
            ZipFault::MissingDataDescriptor => report.push_at_rule(
                SPEC_007,
                Severity::Error,
                format!(
                    "'{name}' sets general purpose bit 3, but no data descriptor follows its data"
                ),
                name.as_str(),
                "ocf.zip.missing_data_descriptor",
                vec![name.clone()],
            ),
        }
    }

    let n = archive.len();
    let mut names = Vec::with_capacity(n);
    let mut epub3_names = Vec::new();
    let mut long_names_seen: HashSet<String> = HashSet::new();
    let mut first_name = String::new();
    let mut first_stored = false;
    for i in 0..n {
        if let Ok(f) = archive.by_index(i) {
            // EPUB requires every ZIP entry's file name to be UTF-8 - a
            // genuinely non-UTF-8 name (confirmed via a real fixture using
            // raw CP437-encoded bytes) makes the archive unusable enough
            // that real epubcheck stops entirely (fatal, no other findings).
            if std::str::from_utf8(f.name_raw()).is_err() {
                report.push_rule(
                    PKG_027,
                    Severity::Fatal,
                    "a ZIP entry's file name is not valid UTF-8",
                    "ocf.filename.not_utf8",
                    vec![],
                );
                return None;
            }
            // zip 9 returns the decoded name as a `Result`; the name was just
            // checked to be UTF-8, so the fallback is never taken.
            let name = f
                .name()
                .map(|n| n.into_owned())
                .unwrap_or_else(|_| String::from_utf8_lossy(f.name_raw()).into_owned());
            if i == 0 {
                first_name = name.clone();
                first_stored = f.compression() == zip::CompressionMethod::Stored;
            }
            // PKG-009/011/012: checked per path *segment* (a directory
            // name is a file name too), on every real entry regardless of
            // whether it's a "publication resource" (confirmed via a real
            // fixture flagging a forbidden character inside META-INF).
            //
            // **A directory ENTRY is skipped, though, and that is not the
            // same statement.** `OCFChecker` runs `OCFFilenameChecker` only
            // in the `else` of `if (resource.isDirectory())`, so epubcheck
            // never asks these of a directory entry — while a directory
            // *name* is still asked, as a segment of the paths of the files
            // inside it. Checking the entry as well reported the same
            // segment twice: `ocf-filepath-utf8-valid` carries both
            // `EPUB/spécial/` and `EPUB/spécial/styles.css`, and drew two
            // PKG-012 against epubcheck's one. An empty offending directory
            // now says nothing, which is also what epubcheck says.
            //
            // The entry stays in `names`: OPF-060 and PKG-014 below both
            // need it.
            if !name.ends_with('/') {
                // SPEC-005: a file name, a directory's as much as a file's,
                // over 255 bytes. Once per path prefix, so a long directory
                // name is one finding however many files sit inside it.
                let mut prefix_end = 0;
                for segment in name.split('/') {
                    prefix_end += segment.len() + 1;
                    if segment.len() > 255
                        && long_names_seen
                            .insert(name[..(prefix_end - 1).min(name.len())].to_string())
                    {
                        report.push_at_rule(
                            SPEC_005,
                            Severity::Error,
                            format!(
                                "the file name '{segment}' is {} bytes long; file names must not exceed 255 bytes",
                                segment.len()
                            ),
                            name.as_str(),
                            "ocf.filename.too_long",
                            vec![segment.to_string(), segment.len().to_string()],
                        );
                    }
                }
                for segment in name.split('/').filter(|s| !s.is_empty()) {
                    // OCF 2.0.1's list is reported now; a character only
                    // EPUB 3.3 forbids waits for the version.
                    if crate::filename::has_ocf2_forbidden_char(segment) {
                        report_forbidden_char(segment, &name, report);
                    } else if crate::filename::has_forbidden_char(segment) {
                        epub3_names.push(Epub3Name::ForbiddenChar {
                            segment: segment.to_string(),
                            name: name.clone(),
                        });
                    }
                    if crate::filename::ends_with_full_stop(segment) {
                        report.push_at_rule(
                            PKG_011,
                            Severity::Error,
                            format!("file name '{segment}' must not end with a full stop"),
                            name.as_str(),
                            "ocf.filename.trailing_full_stop",
                            vec![segment.to_string()],
                        );
                    }
                    if crate::filename::has_non_ascii(segment) {
                        report.push_at_rule(
                            PKG_012,
                            Severity::Usage,
                            format!("file name '{segment}' contains non-ASCII characters"),
                            name.as_str(),
                            "ocf.filename.non_ascii",
                            vec![segment.to_string()],
                        );
                    }
                    // PKG-010 belongs here with its three siblings, and it was the
                    // one missing from the set. epubcheck asks all four in
                    // `OCFFilenameChecker`, which in full-publication mode runs
                    // over **container entries**; we were asking this one of the
                    // manifest *href* instead, in `opf.rs`. That happens to agree
                    // whenever the file exists and disagrees whenever it does not
                    // — probed: a declared-but-absent `a b.xhtml` draws RSC-001
                    // alone from epubcheck and RSC-001 plus PKG-010 from us, and
                    // an `a%20b.xhtml` href whose entry is literally named that
                    // draws OPF-003 there and OPF-003 plus PKG-010 here, because
                    // the space exists only after percent-decoding.
                    //
                    // Asking the container instead also covers the case no
                    // manifest mentions at all, which the href form could not see.
                    if segment.contains(' ') {
                        report.push_at_rule(
                            PKG_010,
                            Severity::Warning,
                            format!("file name '{segment}' contains a space, which older reading systems may not handle"),
                            name.as_str(),
                            "ocf.filename.contains_space",
                            vec![segment.to_string()],
                        );
                    }
                }
            }
            names.push(name);
        } else if let Some(Ok(name)) = archive.name_for_index(i) {
            // Listed in the central directory, but its local header cannot
            // be read: Java's reader lists it too, and fails on opening it.
            // So it is named here and its read becomes PKG-008 like any
            // damaged entry's. Dropped, it read as absent: a container.xml
            // that cannot be read was "missing", RSC-002, where epubcheck
            // reports PKG-008 and RSC-003.
            names.push(name.into_owned());
        }
    }

    // OPF-060: two distinct entry names that collide once case-folded and
    // NFC-normalized (exact duplicates, common/full case-folding, or
    // Unicode canonical-normalization equivalence all confirmed via
    // dedicated real fixtures; mere *compatibility*-normalization
    // equivalence is deliberately not flagged, per another).
    //
    // A collision that needs the normalization is EPUB 3.3's alone: OCF 2.0.1
    // § 3.3 says two names "MAY map to the same string following accent
    // normalization", so it waits for the version. One case folding alone
    // makes is reported now, in both, as it was.
    {
        let mut folded: HashSet<String> = HashSet::new();
        let mut canonical: HashSet<String> = HashSet::new();
        let mut reported = HashSet::new();
        for name in &names {
            let fold = crate::filename::case_fold_key(name);
            let key = crate::filename::canonical_fold_key(name);
            if folded.contains(&fold) {
                if reported.insert(name.clone()) {
                    report_case_fold_collision(name, report);
                }
            } else if canonical.contains(&key) && reported.insert(name.clone()) {
                epub3_names.push(Epub3Name::NormalizationCollision(name.clone()));
            }
            folded.insert(fold);
            canonical.insert(key);
        }
    }

    // PKG-014: a directory entry (name ends with '/') with no other entry
    // nested inside it is an empty directory - confirmed via a real
    // fixture.
    for name in &names {
        if !name.ends_with('/') {
            continue;
        }
        if !names
            .iter()
            .any(|other| other != name && other.starts_with(name.as_str()))
        {
            report.push_at_rule(
                PKG_014,
                Severity::Warning,
                format!("'{name}' is an empty directory"),
                name.as_str(),
                "ocf.container.empty_directory",
                vec![name.to_string()],
            );
        }
    }

    // mimetype: must be the first entry, exact contents, and its ZIP header
    // must carry no extra field (needed so tools can sniff the media type at
    // a fixed byte offset without a full ZIP parse). That it is stored is
    // asked by `check_mimetype_stored`.
    //
    // "First" is judged on the file's leading bytes, as epubcheck judges it,
    // not on the central directory's order. The two part when the directory
    // lists something the bytes do not start with: an end-of-central-
    // directory signature inside the archive comment gave both readers an
    // empty directory, and we reported PKG-006 on a book whose first bytes
    // are the `mimetype` entry. And 16 junk bytes before the first header,
    // which both readers skip, drew nothing here and FATAL PKG-004 there.
    if let Some(finding) = raw_header {
        report_raw_header(finding, report);
    }

    let mut ocf = Ocf {
        archive,
        names,
        skipped,
        epub3_names,
        oversized: Vec::new(),
        unreadable: Vec::new(),
        read_total: 0,
        charged: std::collections::HashSet::new(),
        over_budget: Vec::new(),
        book_budget: MAX_BOOK_BYTES,
        read_cache: ReadCache::default(),
        encrypted: std::collections::HashSet::new(),
        encrypted_forbidden: std::collections::HashSet::new(),
        reads_suspended: false,
        mimetype_compressed: first_name == "mimetype" && !first_stored,
        missing_local_headers,
    };

    // epubcheck's `OCFChecker.checkMimetypeFile` compares the inflated
    // contents, and ignores an `IOException` from reading them ("missing file
    // is reported elsewhere"), so a `mimetype` that cannot be read is no
    // PKG-008 there.
    let mimetype = ocf.read_shared("mimetype");
    ocf.claim_unreadable("mimetype");
    if ocf.has("mimetype")
        && let Some(b) = mimetype
        && *b != b"application/epub+zip"
    {
        report.push_rule(
            PKG_007,
            Severity::Error,
            format!(
                "'mimetype' must contain exactly 'application/epub+zip' (found {:?})",
                String::from_utf8_lossy(&b)
            ),
            "ocf.mimetype.wrong_content",
            vec![String::from_utf8_lossy(&b).into_owned()],
        );
    }

    Some(ocf)
}

/// Parse `META-INF/container.xml` and return every OPF full-path
/// (RSC-002/003/005). Usually a single rootfile, but a multi-rendition
/// package (e.g. an EDUPUB publication with a reflowable + a fixed-layout
/// rendition) legitimately declares more than one — each is validated as
/// its own, independent OPF.
pub fn find_rootfiles(ocf: &mut Ocf, report: &mut Report) -> Vec<String> {
    const CONTAINER: &str = "META-INF/container.xml";
    if !ocf.has(CONTAINER) {
        report.push_rule(
            RSC_002,
            Severity::Fatal,
            "Required META-INF/container.xml is missing",
            "ocf.container.missing_container_xml",
            vec![],
        );
        return Vec::new();
    }

    let Some(bytes) = ocf.read_shared(CONTAINER) else {
        // Unreadable rather than absent (absence was reported above): PKG-008
        // comes at the end of the run, and epubcheck, having found no
        // rootfile in what it could not read, adds RSC-003.
        if ocf.is_unreadable(CONTAINER) {
            report.push_at_rule(
                RSC_003,
                Severity::Error,
                "container.xml could not be read, so no <rootfile> with media-type \
                 'application/oebps-package+xml' was found",
                CONTAINER,
                "ocf.container.unreadable",
                vec![],
            );
        }
        return Vec::new();
    };
    let text = crate::encoding::decode_xml(&bytes);
    let doc = match parse_xml(&text) {
        Ok(d) => d,
        Err(e) => {
            report.push_malformed_xml(
                RSC_005,
                Severity::Error,
                format!(
                    "META-INF/container.xml is not well-formed XML: {}",
                    parse_error_detail(&text, &e, false)
                ),
                CONTAINER,
                &e,
                &text,
                false,
                "ocf.container.malformed_xml",
            );
            return Vec::new();
        }
    };

    // OPF-016/017: a `<rootfile>` that cannot say where its package document
    // is. Reported on *every* rootfile, whatever its media type - epubcheck's
    // handler runs before it looks at the type, so a mistyped rootfile still
    // gets told its full-path is missing rather than being passed over in
    // silence. Both cases then drop out of `paths` below, as they must: there
    // is no path to follow.
    // Only container-namespace `<rootfile>`s count, as only those reach
    // epubcheck's `OCFContainerFileHandler`: a container.xml in the wrong
    // namespace declares no package document at all (RSC-003), where we used
    // to match by local name and validate the book as usual.
    for rf in doc
        .descendants()
        .filter(|n| is_container_element(n, "rootfile"))
    {
        match rf.attr_no_ns("full-path") {
            None => report.push_node(
                OPF_016,
                Severity::Error,
                "element \"rootfile\" is missing required attribute \"full-path\"",
                CONTAINER,
                rf,
                "ocf.rootfile.missing_full_path",
                vec![],
            ),
            // Whitespace-only counts as empty, matching epubcheck's
            // `fullPath.trim().isEmpty()`.
            Some(p) if p.trim().is_empty() => report.push_node(
                OPF_017,
                Severity::Error,
                "attribute \"full-path\" on element \"rootfile\" must not be empty",
                CONTAINER,
                rf,
                "ocf.rootfile.empty_full_path",
                vec![],
            ),
            // EPUB 3.3 § 4.2.6.3.1, a "path-relative-scheme-less-URL string"
            // relative to the root, and OCF 2.0.1 § 3.5.1's RFC 3986
            // path-rootless: neither starts with `/`. Parsed against the
            // container root URL (§ 4.2.6.2) it still names the file, so the
            // package is read on, as epubcheck does (RSC-026). Saying "not
            // found" was false (epub-test-books
            // `rootfile-full-path-absolute`, `rootfile-absolute-path`).
            Some(p) if is_root_absolute(p) => report.push_node(
                RSC_026,
                Severity::Error,
                format!(
                    "full-path '{p}' starts with '/'; it must be a path relative to the container root"
                ),
                CONTAINER,
                rf,
                "ocf.rootfile.path_absolute",
                vec![p.to_string()],
            ),
            Some(_) => {}
        }
    }

    // RSC-003: need at least one <rootfile> with the OPF media type and a full-path.
    // The media type is trimmed first (`processRootFile`), so padding
    // around it still declares a package document.
    let paths: Vec<String> = doc
        .descendants()
        .filter(|n| {
            is_container_element(n, "rootfile")
                && n.attr_no_ns("media-type").map(str::trim)
                    == Some("application/oebps-package+xml")
        })
        .filter_map(|n| n.attr_no_ns("full-path"))
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            if is_root_absolute(p) {
                p[1..].to_string()
            } else {
                p.to_string()
            }
        })
        .collect();

    if paths.is_empty() {
        report.push_full(
            RSC_003,
            Severity::Error,
            "container.xml has no <rootfile> with media-type \
             'application/oebps-package+xml' and a full-path (OPF location)",
            CONTAINER,
            Position::of(doc.root_element()),
            "ocf.container.no_package_rootfile",
            vec![],
        );
    }

    paths
}

/// A `full-path` that starts with one `/`: path-absolute, resolved against
/// the container root URL to the same file without it. `//` starts a host.
pub(crate) fn is_root_absolute(p: &str) -> bool {
    p.starts_with('/') && !p.starts_with("//")
}

/// A container-namespace element named `name` that survives the removal both
/// specifications apply first: an element from another namespace goes with
/// its whole content (EPUB 3.3 § 4.2.6.3.1, OCF 2.0.1 § 3.5.1), so a
/// `rootfile` or `link` inside one is not there.
pub(crate) fn is_container_element(n: &roxmltree::Node, name: &str) -> bool {
    n.is_element()
        && n.tag_name().name() == name
        && n.ancestors()
            .filter(|a| a.is_element())
            .all(|a| a.tag_name().namespace() == Some(crate::rng::CONTAINER_NS))
}

/// RSC-005: `META-INF/container.xml` against `schemas/container.rng`, entered
/// at the grammar for the version the publication is validated as.
///
/// epubcheck validates the container file only once it has a package
/// document to follow (`OCFChecker.checkOtherMetaFiles`, after
/// `checkDeclaredPackageDocuments`): no rootfile is RSC-003 and nothing else,
/// a rootfile whose file is missing is OPF-002 and nothing else, and a
/// first package document that will not parse stops the check there too. So
/// this runs under the same three conditions, and a schema error never comes
/// on top of one of those.
pub fn check_container_schema(
    ocf: &mut Ocf,
    opf_paths: &[String],
    epub3: bool,
    report: &mut Report,
) {
    const CONTAINER: &str = "META-INF/container.xml";
    if opf_paths.is_empty() || !opf_paths.iter().all(|p| ocf.has(p)) {
        return;
    }
    let first_parses = ocf
        .read(&opf_paths[0])
        .is_some_and(|b| parse_xml(&crate::encoding::decode_xml(&b)).is_ok());
    if !first_parses {
        return;
    }
    let Some(bytes) = ocf.read_shared(CONTAINER) else {
        return;
    };
    let text = crate::encoding::decode_xml(&bytes);
    let Ok(doc) = parse_xml(&text) else {
        return;
    };
    // Both specifications validate the file only after removing elements and
    // attributes from other namespaces (EPUB 3.3 § 4.2.6.3.1, OCF 2.0.1
    // § 3.5.1). epubcheck 5.4.0 validates them as written and reports RSC-005
    // (w3c/epubcheck#1754); we follow the specifications. At EPUB 3 the
    // rendition namespace is part of the definition, since Multiple-Rendition
    // Publications extends the container with it; at EPUB 2 it is another
    // namespace like any other.
    let grammar = crate::rng::container_grammar(epub3);
    let keep: &[&str] = if epub3 {
        &[crate::rng::CONTAINER_NS, crate::renditions::RENDITION_NS]
    } else {
        &[crate::rng::CONTAINER_NS]
    };
    for blame in crate::rng::validate_node_report_in_namespaces(&grammar, doc.root_element(), keep)
    {
        crate::opf::push_blame(report, CONTAINER, "ocf.container.schema_violation", &blame);
    }
    if epub3 {
        crate::renditions::check_container_rules(&doc, report);
        check_container_link_hrefs(&doc, report);
    }
}

/// EPUB 3.3 `sec-container.xml-link-elem`: a container `link`'s `href` "MUST
/// be a path-relative-scheme-less-URL string", so not `/OEBPS/…`, not
/// `//host/…` and not a URL with a scheme. epubcheck 5.4.0 does not check it
/// (epub-test-books `container-link-href-absolute`); the same value on a
/// `rootfile` is RSC-026.
fn check_container_link_hrefs(doc: &roxmltree::Document, report: &mut Report) {
    const CONTAINER: &str = "META-INF/container.xml";
    for link in doc
        .descendants()
        .filter(|n| is_container_element(n, "link"))
    {
        let Some(href) = link.attr_no_ns("href") else {
            continue;
        };
        let h = href.trim_matches(crate::url::is_url_edge_space);
        let why = if h.starts_with("//") {
            "starts with '//'"
        } else if is_root_absolute(h) {
            "starts with '/'"
        } else if crate::url::scheme(h).is_some() {
            "has a scheme"
        } else {
            continue;
        };
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("link href '{href}' {why}; it must be a path-relative-scheme-less URL"),
            CONTAINER,
            link,
            "ocf.container.link_href_not_path_relative",
            vec![href.to_string()],
        );
    }
}

/// If `META-INF/encryption.xml` is present, report each encrypted resource as
/// RSC-004 (INFO) — its content is not validated. Also checks the file's
/// own content model: root element name, `Id`-attribute uniqueness, and
/// (IDPF compression extension) `Compression` attribute validity.
/// The files no publication may encrypt, besides its package documents:
/// EPUB 3.3 § 4.2.6.3.2.1 ("EPUB creators MUST NOT encrypt the following
/// files") and OCF 2.0.1 § 3.5.2 ("The following files MUST never be
/// encrypted") give the same list.
const NEVER_ENCRYPTED: [&str; 7] = [
    "mimetype",
    "META-INF/container.xml",
    "META-INF/encryption.xml",
    "META-INF/manifest.xml",
    "META-INF/metadata.xml",
    "META-INF/rights.xml",
    "META-INF/signatures.xml",
];

/// `OriginalLength`'s lexical space as the compression extension uses it: a
/// non-empty run of ASCII digits, not all zero (see #146). Leading zeros are
/// kept, as XML Schema's `positiveInteger` keeps them (`007` is 7).
fn is_positive_integer(v: &str) -> bool {
    !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.bytes().any(|b| b != b'0')
}

/// `0`, `00` and so on.
fn is_zero(v: &str) -> bool {
    !v.is_empty() && v.bytes().all(|b| b == b'0')
}

pub fn check_encryption(
    ocf: &mut Ocf,
    opf_paths: &[String],
    report: &mut Report,
    epub3: Option<bool>,
) {
    const ENC: &str = "META-INF/encryption.xml";
    if !ocf.has(ENC) {
        return;
    }
    let Some(bytes) = ocf.read_shared(ENC) else {
        return;
    };
    // Collected locally and handed to `ocf` at the end: the walk below
    // borrows a document parsed out of these bytes, so `ocf` cannot be
    // mutated while it is alive.
    let mut encrypted: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut forbidden: std::collections::HashSet<String> = std::collections::HashSet::new();
    let text = crate::encoding::decode_xml(&bytes);
    let doc = match parse_xml(&text) {
        Ok(d) => d,
        Err(e) => {
            report.push_malformed_xml(
                RSC_005,
                Severity::Error,
                format!(
                    "META-INF/encryption.xml is not well-formed XML: {}",
                    parse_error_detail(&text, &e, false)
                ),
                ENC,
                &e,
                &text,
                false,
                "ocf.encryption.malformed_xml",
            );
            return;
        }
    };

    // A wrong root is one schema error, and the schema reads no further. But
    // it does not stop epubcheck reading the entries: `OCFEncryptionFileHandler`
    // looks for `CipherReference` under `EncryptedData` whatever the root is
    // called, so the files stay encrypted (RSC-004, RSC-007, OBS-001 as
    // usual). Returning here left them unregistered, and their content was
    // parsed as if plain.
    let root_ok = doc.root_element().tag_name().name() == "encryption";
    if !root_ok {
        report.push_node(
            RSC_005,
            Severity::Error,
            "expected element \"encryption\" as the root of META-INF/encryption.xml",
            ENC,
            doc.root_element(),
            "ocf.encryption.wrong_root_element",
            Vec::new(),
        );
    } else {
        check_encryption_children(doc.root_element(), report, epub3);
    }

    // Every `Id` attribute (on any element - EncryptedKey/EncryptedData/...)
    // must be unique across the whole document; a value shared by more
    // than one element is reported once *per element* sharing it
    // (confirmed via a real 2-element-sharing-1-id fixture expecting
    // exactly 2 findings, not 1).
    let mut by_id: HashMap<&str, u32> = HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attr_no_ns("Id") {
            *by_id.entry(id).or_insert(0) += 1;
        }
    }
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = n.attr_no_ns("Id")
            && by_id.get(id).copied().unwrap_or(0) > 1
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                format!("Duplicate \"Id\" value '{id}'"),
                ENC,
                n,
                "ocf.encryption.duplicate_id",
                vec![id.to_string()],
            );
        }
    }

    // The IDPF compression extension's <Compression Method="0|8"
    // OriginalLength="<positive integer>"/>: EPUB 3.3 `sec-enc-compression`,
    // "Value is a positive integer", so `0` and `00` are invalid too (see #146).
    // The clause is EPUB 3's; for an EPUB 2 book, or one whose version is
    // unknown, nothing says more than epubcheck's `nonNegativeInteger`, so
    // zero stays accepted there.
    let zero_ok = epub3 != Some(true);
    for n in doc
        .descendants()
        .filter(|n| root_ok && n.is_element() && n.tag_name().name() == "Compression")
    {
        if let Some(method) = n.attr_no_ns("Method")
            && !matches!(method, "0" | "8")
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                "value of attribute \"Method\" is invalid",
                ENC,
                n,
                "ocf.encryption.invalid_compression_method",
                vec![method.to_string()],
            );
        }
        if let Some(len) = n.attr_no_ns("OriginalLength")
            && !(is_positive_integer(len) || zero_ok && is_zero(len))
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                "value of attribute \"OriginalLength\" is invalid",
                ENC,
                n,
                "ocf.encryption.invalid_original_length",
                vec![len.to_string()],
            );
        }
    }

    // A `CipherReference` names a container entry, and the entry can be gone —
    // the shape a user meets after deleting an obfuscated font and leaving its
    // `encryption.xml` behind (JSWolf, MobileRead #223). epubcheck reports
    // **RSC-007 instead of RSC-004** there: an encrypted resource that is not
    // in the container is not a file whose content was skipped, it is a
    // reference to nothing.
    //
    // **This gap had a comment claiming it was covered.** The PKG-026 check in
    // `opf.rs` skips a cipher reference whose target is absent, saying "a
    // missing resource is already reported elsewhere (RSC-001/004)" — and
    // nothing did: RSC-004 says a file is *encrypted*, never that it is
    // missing, and no site emits RSC-001 for this. That is the silent-skip
    // shape this project keeps meeting, where a case falls between two checks
    // and reports nothing at all, which is the one failure a user cannot
    // notice.
    //
    // It is also the per-source reference problem again: epubcheck resolves
    // every registered reference through one path, while resolution here is
    // written per source — NCX `<content src>`, content-document hrefs,
    // `epub:textref`, the `<guide>` (added after 0.9.14) — and this source was
    // never added to the list.
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "CipherReference")
    {
        if let Some(uri) = n.attr_no_ns("URI") {
            // Container-relative, not relative to META-INF — the same base the
            // PKG-026 check resolves against, confirmed there against real
            // fixtures whose OPF sits in a subdirectory.
            let resolved = crate::opf::nfc(&crate::opf::resolve("", uri));
            if !ocf
                .names
                .iter()
                .chain(&ocf.skipped)
                .any(|n| crate::opf::nfc(n) == resolved)
            {
                report.push_node(
                    RSC_007,
                    Severity::Error,
                    format!("encrypted resource '{uri}' is not present in the container"),
                    ENC,
                    n,
                    "ocf.encryption.missing_resource",
                    vec![uri.to_string()],
                );
                continue;
            }
            // The set is the whole of this pass's output now. **RSC-004
            // itself moved to the manifest** (`opf::check_encrypted_resources`)
            // because that is where epubcheck reports it: from
            // `PublicationResourceChecker`, which `OPFChecker` constructs once
            // per manifest item. A file that is encrypted but *undeclared*
            // therefore draws OPF-003 from epubcheck and nothing else — no
            // checker ever runs over it, so there is nothing that "will not be
            // checked" — while reporting from here invented the message for
            // exactly those files. One of epubcheck's own fixtures
            // (`ocf-encryption-compression-attributes-invalid-error`) is that
            // shape.
            //
            // The set still has to be built here rather than there: `read_content`
            // has to decline these entries during every pass, and one of the
            // renditions of a multi-rendition book may not declare a file the
            // other does.
            // SPEC-001: a file the specifications say no publication may
            // encrypt. epubcheck 5.4.0 has no check for this list; its PKG-026
            // asks only of manifest items, and none of these is one.
            if NEVER_ENCRYPTED.contains(&resolved.as_str())
                || opf_paths.iter().any(|p| crate::opf::nfc(p) == resolved)
            {
                report.push_node(
                    crate::ids::SPEC_001,
                    Severity::Error,
                    format!("'{uri}' is declared encrypted, and this file must never be encrypted"),
                    ENC,
                    n,
                    "ocf.encryption.forbidden_file",
                    vec![uri.to_string()],
                );
                forbidden.insert(resolved.clone());
            }
            encrypted.insert(resolved.clone());
        }
    }
    // Hand the set to the container so the content passes can skip these
    // entries. Every early `return` above happens before any
    // `<CipherReference>` was read, so there is nothing to lose on those
    // paths.
    ocf.encrypted = encrypted;
    ocf.encrypted_forbidden = forbidden;
}

/// The content model of `<encryption>`: one or more `EncryptedData` or
/// `EncryptedKey` children from the XML Encryption namespace, and nothing else.
///
/// epubcheck's `ocf-encryption-30.rnc` wraps the whole xmlenc grammar in
/// `element encryption { grammar { … }+ }` with `start = xenc_EncryptedData |
/// xenc_EncryptedKey`, which is the entire rule: the `+` is the cardinality and
/// the `start` is the vocabulary. Nothing else about xmlenc is checked here —
/// the surrounding function's scope is deliberately "presence and shape", and
/// this closes the one gap a user actually met.
///
/// Reported by JSWolf (MobileRead #221) after deleting an obfuscated font from
/// a book and leaving its now-childless `encryption.xml` behind — an editing
/// accident, not a producer bug, which is why a shelf of finished books says
/// nothing about it: only 2 of 385 carry the file at all and both are canonical.
///
/// **Both halves are needed, not just the one that was reported.** A book with
/// a foreign child draws two findings from epubcheck — the child is rejected
/// *and* the element is still incomplete — so implementing only the emptiness
/// case would leave `<encryption><foo/></encryption>` reported as complete. That
/// is the gap-between-two-checks shape this project keeps meeting: the case no
/// check owns reports nothing at all.
fn check_encryption_children(root: roxmltree::Node, report: &mut Report, epub3: Option<bool>) {
    const XENC: &str = "http://www.w3.org/2001/04/xmlenc#";
    const EXPECTED: &str = "expected one of \"enc:EncryptedData\", \"enc:EncryptedKey\"";

    let mut encrypted_items = 0usize;
    for child in root.children().filter(|n| n.is_element()) {
        let name = child.tag_name();
        if name.namespace() == Some(XENC) && matches!(name.name(), "EncryptedData" | "EncryptedKey")
        {
            encrypted_items += 1;
            check_encrypted_item(child, report, epub3);
            continue;
        }
        // Named with the conventional `enc:` prefix when it is in the xmlenc
        // namespace, for the same reason `qualified_attribute_name` does it in
        // the RELAX NG engine: `roxmltree` hands back the local name, and a
        // bare "EncryptedDataX" sends the reader hunting for something their
        // file does not literally contain.
        let shown = if name.namespace() == Some(XENC) {
            format!("enc:{}", name.name())
        } else {
            name.name().to_string()
        };
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"{shown}\" is not allowed here; {EXPECTED}"),
            "META-INF/encryption.xml",
            child,
            "ocf.encryption.child_not_allowed",
            vec![shown.clone()],
        );
    }

    if encrypted_items == 0 {
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"encryption\" has incomplete content; {EXPECTED}"),
            "META-INF/encryption.xml",
            root,
            "ocf.encryption.incomplete_content",
            Vec::new(),
        );
    }
}

/// The content model *inside* one `EncryptedData`/`EncryptedKey`, which is
/// where the version split lives (Doitsu, MobileRead #233; issue #88).
///
/// `check_encryption_children` above asks only which children `<encryption>`
/// has; nothing looked inside them, so an `<enc:EncryptedData>` with no
/// `<enc:CipherData>` — the exact file that was reported — was accepted, and
/// the RSC-004/RSC-007 pass then found no `CipherReference` to walk and stayed
/// silent too. Two checks, and the case between them reported nothing at all.
///
/// **The requirement inverts between versions**, which a single rule would get
/// wrong for half of all books. Measured against epubcheck 5.3.0, one book per
/// shape, rather than read off the spec:
///
/// | inside `EncryptedData` | EPUB 2 | EPUB 3 |
/// |---|---|---|
/// | nothing | missing `enc:EncryptionMethod` | missing `enc:CipherData` |
/// | `EncryptionMethod` only | *silent* | missing `enc:CipherData` |
/// | `CipherData` only | `CipherData` "not allowed yet" | *silent* |
/// | empty `CipherData` | expected `CipherReference`/`CipherValue` | same |
///
/// which is `schema/20/rng/xenc-schema.rng` (method required, cipher optional)
/// against `schema/30/mod/security/xenc-schema.rnc` (method optional, cipher
/// required). The EPUB 2 arm is a *sequence*, so a `CipherData` preceding the
/// method is reported even when both are present.
///
/// `epub3 == None` means no rootfile parsed and the version is genuinely
/// unknown. Only the version-independent rule runs then: guessing would invent
/// an error on a book already being reported for something worse.
fn check_encrypted_item(item: roxmltree::Node, report: &mut Report, epub3: Option<bool>) {
    const XENC: &str = "http://www.w3.org/2001/04/xmlenc#";
    let shown = format!("enc:{}", item.tag_name().name());

    let child = |local: &str| {
        item.children().find(|n| {
            n.is_element() && n.tag_name().namespace() == Some(XENC) && n.tag_name().name() == local
        })
    };
    let index = |local: &str| {
        item.children()
            .filter(|n| n.is_element())
            .position(|n| n.tag_name().namespace() == Some(XENC) && n.tag_name().name() == local)
    };

    let method = child("EncryptionMethod");
    let cipher = child("CipherData");

    // Which element this version requires, or `None` when the version is
    // unknown and neither may be asserted. Written as one lookup and one
    // report rather than an arm each: the two branches differ only in the
    // element they name, and a second copy of the `push_node` is where the
    // two would drift apart.
    let required = match epub3 {
        Some(true) if cipher.is_none() => Some("enc:CipherData"),
        Some(false) if method.is_none() => Some("enc:EncryptionMethod"),
        _ => None,
    };
    if let Some(required) = required {
        report.push_node(
            RSC_005,
            Severity::Error,
            format!(
                "element \"{shown}\" has incomplete content; \
                 missing required element \"{required}\""
            ),
            "META-INF/encryption.xml",
            item,
            "ocf.encryption.item_incomplete",
            vec![shown.clone(), required.to_string()],
        );
    }

    // **Order is version-independent, and assuming otherwise was a mistake
    // caught by probing the case rather than by reasoning about it.** Both
    // `EncryptedType` definitions are sequences, not interleaves, so a
    // `CipherData` before the `EncryptionMethod` is an error at 3.0 too - and
    // the first version of this check sat inside the EPUB 2 arm, which left
    // 3.0 silent on a file epubcheck reports.
    //
    // epubcheck words the two versions differently ("not allowed yet" plus a
    // second error at 2.0, "not allowed here" alone at 3.0) and we report one
    // finding either way. Lower than epubcheck at 2.0, never higher: the same
    // cascade-suppression shape already documented for RSC-005.
    if let (Some(m), Some(c)) = (index("EncryptionMethod"), index("CipherData"))
        && c < m
    {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"enc:CipherData\" must follow \"enc:EncryptionMethod\"",
            "META-INF/encryption.xml",
            cipher.expect("indexed above"),
            "ocf.encryption.item_out_of_order",
            vec![
                "enc:CipherData".to_string(),
                "enc:EncryptionMethod".to_string(),
            ],
        );
    }

    // Also version-independent: `CipherData` is
    // `(CipherValue | CipherReference)` in both grammars.
    if let Some(c) = cipher
        && !c.children().any(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(XENC)
                && matches!(n.tag_name().name(), "CipherValue" | "CipherReference")
        })
    {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"enc:CipherData\" has incomplete content; \
             expected element \"enc:CipherReference\" or \"enc:CipherValue\"",
            "META-INF/encryption.xml",
            c,
            "ocf.encryption.cipher_data_incomplete",
            Vec::new(),
        );
    }
}

/// If `META-INF/signatures.xml` is present, checks its root element name
/// (RSC-005 if not "signatures") - its actual signature content isn't
/// validated, same "presence/shape only" scope as `check_encryption`.
/// The encoding of each `META-INF` file epubcheck parses, graded as
/// [`crate::encoding`] grades any XML resource (all of them are checked as
/// `application/xml`, so UTF-16 is RSC-027 here).
///
/// `container.xml` is parsed whenever it is present. `encryption.xml`,
/// `metadata.xml` and `signatures.xml` are parsed only once the container
/// file has named package documents that all exist: `OCFChecker.check()`
/// returns before `checkEncryptionFile` / `checkOtherMetaFiles` otherwise.
/// `manifest.xml` and `rights.xml` are never parsed, so never graded.
pub fn check_meta_inf_encodings(
    ocf: &mut Ocf,
    opf_paths: &[String],
    validated_as_3: bool,
    report: &mut Report,
) {
    let mut files = vec!["META-INF/container.xml"];
    if !opf_paths.is_empty() && opf_paths.iter().all(|p| ocf.has(p)) {
        files.extend([
            "META-INF/encryption.xml",
            "META-INF/metadata.xml",
            "META-INF/signatures.xml",
        ]);
    }
    for name in files {
        if !ocf.has(name) {
            continue;
        }
        // A resource over the read cap is graded from its head alone, as
        // every resource used to be.
        let read = match ocf.read_content(name) {
            Some(b) => Some((b, true)),
            None => ocf
                .read_head_content(name, crate::encoding::SNIFF_LEN as u64)
                .map(|b| (Arc::new(b), false)),
        };
        if let Some((bytes, whole)) = read {
            if whole {
                crate::encoding::check(&bytes, name, "application/xml", validated_as_3, report);
            } else {
                crate::encoding::check_head(
                    &bytes,
                    name,
                    "application/xml",
                    validated_as_3,
                    report,
                );
            }
            let head = &bytes[..bytes.len().min(crate::encoding::SNIFF_LEN)];
            // HTM-001, as for every XML file epubcheck parses (OCF 2.0.1
            // § 1.3: "compatible with the XML 1.0 specification").
            crate::htm::check_xml_version(&crate::encoding::decode_xml(head), name, report);
        }
    }
}

/// OCF 2.0.1's rules for three optional `META-INF` files. At EPUB 3 only
/// `metadata.xml` is asked, and as a warning: EPUB 3.3 § 4.2.6.3.4, creators
/// "SHOULD use only namespace-qualified elements" (its other SHOULD, the root
/// element, comes with leave to use another). epubcheck 5.4.0
/// checks none of them (epub-test-books, 2026-11-12). Each is RSC-005:
///
/// - `manifest.xml`, § 3.5.2: "the file's content MUST be as defined in the
///   ODF 1.0 manifest schema". Asked: well-formed, and the root is ODF's
///   `manifest:manifest`. The rest of the ODF grammar is not;
/// - `metadata.xml`, § 3.5.3: "MUST be valid XML with namespace-qualified
///   elements". Asked: well-formed, and every element in a namespace;
/// - `rights.xml`, § 3.5.6: "MUST be a well-formed XML document which uses
///   and conforms to XML Namespaces".
pub fn check_meta_files(ocf: &mut Ocf, validated_as_3: bool, report: &mut Report) {
    const ODF_MANIFEST_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
    for name in [
        "META-INF/manifest.xml",
        "META-INF/metadata.xml",
        "META-INF/rights.xml",
    ] {
        if (validated_as_3 && name != "META-INF/metadata.xml") || !ocf.has(name) {
            continue;
        }
        let Some(bytes) = ocf.read_shared(name) else {
            continue;
        };
        let text = crate::encoding::decode_xml(&bytes);
        let doc = match parse_xml(&text) {
            Ok(d) => d,
            Err(_) if validated_as_3 => continue,
            Err(e) => {
                report.push_malformed_xml(
                    RSC_005,
                    Severity::Error,
                    format!(
                        "{name} is not well-formed XML: {}",
                        parse_error_detail(&text, &e, false)
                    ),
                    name,
                    &e,
                    &text,
                    false,
                    "ocf.meta_inf.malformed_xml",
                );
                continue;
            }
        };
        let root = doc.root_element();
        match name {
            "META-INF/manifest.xml"
                if !(root.tag_name().name() == "manifest"
                    && root.tag_name().namespace() == Some(ODF_MANIFEST_NS)) =>
            {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "expected element \"manifest\" in the ODF manifest namespace as the root of META-INF/manifest.xml",
                    name,
                    root,
                    "ocf.manifest_xml.wrong_root_element",
                    vec![root.tag_name().name().to_string()],
                );
            }
            "META-INF/metadata.xml" => {
                if let Some(n) = doc
                    .descendants()
                    .find(|n| n.is_element() && n.tag_name().namespace().is_none())
                {
                    let (id, severity, verb) = if validated_as_3 {
                        (RSC_017, Severity::Warning, "should")
                    } else {
                        (RSC_005, Severity::Error, "must")
                    };
                    report.push_node(
                        id,
                        severity,
                        format!(
                            "element \"{}\" in META-INF/metadata.xml is in no namespace; its elements {verb} be namespace-qualified",
                            n.tag_name().name()
                        ),
                        name,
                        n,
                        "ocf.metadata_xml.unqualified_element",
                        vec![n.tag_name().name().to_string()],
                    );
                }
            }
            _ => {}
        }
    }
}

pub fn check_signatures(ocf: &mut Ocf, report: &mut Report) {
    const SIG: &str = "META-INF/signatures.xml";
    if !ocf.has(SIG) {
        return;
    }
    let Some(bytes) = ocf.read_shared(SIG) else {
        return;
    };
    let text = crate::encoding::decode_xml(&bytes);
    let doc = match parse_xml(&text) {
        Ok(d) => d,
        Err(e) => {
            report.push_malformed_xml(
                RSC_005,
                Severity::Error,
                format!(
                    "META-INF/signatures.xml is not well-formed XML: {}",
                    parse_error_detail(&text, &e, false)
                ),
                SIG,
                &e,
                &text,
                false,
                "ocf.signatures.malformed_xml",
            );
            return;
        }
    };
    if doc.root_element().tag_name().name() != "signatures" {
        report.push_node(
            RSC_005,
            Severity::Error,
            "expected element \"signatures\" as the root of META-INF/signatures.xml",
            SIG,
            doc.root_element(),
            "ocf.signatures.wrong_root_element",
            Vec::new(),
        );
    }
}

#[cfg(test)]
mod encryption_content_model_tests {
    use crate::report::Report;

    /// Runs the `<encryption>` content model over `body` and returns the
    /// `(rule, message)` pairs, in document order. `epub3` is the publication
    /// version, which the content model inside an `EncryptedData` depends on
    /// (issue #88); the callers that predate it pass `None`, the version this
    /// file's own root-level rules do not vary with.
    fn findings_v(body: &str, epub3: Option<bool>) -> Vec<(&'static str, String)> {
        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">{body}</encryption>"#
        );
        let doc = crate::ocf::parse_xml(&xml).expect("fixture must parse");
        let mut report = Report::new();
        super::check_encryption_children(doc.root_element(), &mut report, epub3);
        report
            .messages
            .iter()
            .map(|m| (m.rule.expect("a rule"), m.text.clone()))
            .collect()
    }

    fn findings(body: &str) -> Vec<(&'static str, String)> {
        findings_v(body, None)
    }

    const ENCRYPTED_DATA: &str = r#"
  <enc:EncryptedData>
    <enc:CipherData><enc:CipherReference URI="OEBPS/f.otf"/></enc:CipherData>
  </enc:EncryptedData>"#;

    /// The control, and the half that decides whether this rule may ship at
    /// all: a real encrypted book must stay silent. Both shelf books that
    /// carry `encryption.xml` have exactly this shape.
    #[test]
    fn a_conforming_encryption_file_is_silent() {
        assert_eq!(findings(ENCRYPTED_DATA), vec![]);
    }

    /// Doitsu, MobileRead #233 (issue #88): the content model *inside* an
    /// `EncryptedData`. Every cell below was measured against epubcheck 5.3.0
    /// with one book per shape, not read off the spec, because the
    /// requirement **inverts between versions** and a rule written from either
    /// grammar alone is a false positive on the other half of the world.
    ///
    /// The `None` row is the case where no rootfile parsed: only the shared
    /// rule may fire, since guessing a version would invent an error on a book
    /// already being reported for something worse.
    #[test]
    fn an_encrypted_item_content_model_depends_on_the_version() {
        const EMPTY: &str = "<enc:EncryptedData></enc:EncryptedData>";
        const METHOD_ONLY: &str = "<enc:EncryptedData><enc:EncryptionMethod \
             Algorithm=\"http://www.idpf.org/2008/embedding\"/></enc:EncryptedData>";
        const CIPHER_ONLY: &str = "<enc:EncryptedData><enc:CipherData>\
             <enc:CipherReference URI=\"OEBPS/f.otf\"/></enc:CipherData></enc:EncryptedData>";

        let rules = |body: &str, epub3: Option<bool>| -> Vec<&'static str> {
            findings_v(body, epub3)
                .into_iter()
                .map(|(r, _)| r)
                .collect()
        };

        // EPUB 3 wants the cipher; the method is optional.
        assert_eq!(
            rules(EMPTY, Some(true)),
            vec!["ocf.encryption.item_incomplete"]
        );
        assert_eq!(
            rules(METHOD_ONLY, Some(true)),
            vec!["ocf.encryption.item_incomplete"]
        );
        assert_eq!(rules(CIPHER_ONLY, Some(true)), Vec::<&str>::new());

        // EPUB 2 wants the method; the cipher is optional. Exactly reversed.
        assert_eq!(
            rules(EMPTY, Some(false)),
            vec!["ocf.encryption.item_incomplete"]
        );
        assert_eq!(rules(METHOD_ONLY, Some(false)), Vec::<&str>::new());
        assert_eq!(
            rules(CIPHER_ONLY, Some(false)),
            vec!["ocf.encryption.item_incomplete"]
        );

        // Unknown version: neither requirement is asserted.
        for body in [EMPTY, METHOD_ONLY, CIPHER_ONLY] {
            assert_eq!(rules(body, None), Vec::<&str>::new(), "body {body}");
        }

        // `EncryptedKey` takes the same model - measured, and it is the half
        // an implementation written from the reported case alone would miss.
        assert_eq!(
            rules("<enc:EncryptedKey></enc:EncryptedKey>", Some(true)),
            vec!["ocf.encryption.item_incomplete"]
        );
    }

    /// The two rules that do **not** vary with the version, which is the part
    /// the first draft of this check got wrong: it put the ordering rule
    /// inside the EPUB 2 arm on the assumption that only OPF 2.0.1's grammar
    /// is a sequence. Both are, so EPUB 3 was left silent on a file epubcheck
    /// reports. Probing the case is what found it - the assumption read fine.
    #[test]
    fn cipher_data_shape_and_ordering_do_not_vary_with_the_version() {
        const SWAPPED: &str = "<enc:EncryptedData><enc:CipherData>\
             <enc:CipherReference URI=\"OEBPS/f.otf\"/></enc:CipherData>\
             <enc:EncryptionMethod Algorithm=\"http://www.idpf.org/2008/embedding\"/>\
             </enc:EncryptedData>";
        const EMPTY_CIPHER: &str = "<enc:EncryptedData>\
             <enc:EncryptionMethod Algorithm=\"http://www.idpf.org/2008/embedding\"/>\
             <enc:CipherData></enc:CipherData></enc:EncryptedData>";

        for v in [Some(true), Some(false), None] {
            let swapped: Vec<_> = findings_v(SWAPPED, v).into_iter().map(|(r, _)| r).collect();
            assert!(
                swapped.contains(&"ocf.encryption.item_out_of_order"),
                "a CipherData before the EncryptionMethod is an error at every version ({v:?})"
            );
            let empty: Vec<_> = findings_v(EMPTY_CIPHER, v)
                .into_iter()
                .map(|(r, _)| r)
                .collect();
            assert_eq!(
                empty,
                vec!["ocf.encryption.cipher_data_incomplete"],
                "an empty CipherData needs a CipherReference or CipherValue ({v:?})"
            );
        }
    }

    /// JSWolf, MobileRead #221: an `encryption.xml` left behind after its
    /// obfuscated font was deleted. epubcheck reports
    /// `element "encryption" incomplete`; we reported nothing at all.
    #[test]
    fn an_encryption_element_with_no_encrypted_items_is_incomplete() {
        let f = findings("\n");
        assert_eq!(
            f.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
            vec!["ocf.encryption.incomplete_content"]
        );
        assert!(
            f[0].1.contains("enc:EncryptedData") && f[0].1.contains("enc:EncryptedKey"),
            "the message must name what was expected; got {}",
            f[0].1
        );
    }

    /// `EncryptedKey` satisfies the model on its own - the grammar's `start`
    /// is a choice, not a sequence, so requiring `EncryptedData` would invent
    /// an error on a key-only file.
    #[test]
    fn an_encrypted_key_alone_satisfies_the_model() {
        assert_eq!(findings("<enc:EncryptedKey/>"), vec![]);
    }

    /// **Two findings, not one.** A foreign child is rejected *and* leaves the
    /// element incomplete, which is what epubcheck reports for this shape.
    /// Implementing only the emptiness half would have called
    /// `<encryption><foo/></encryption>` complete - the gap-between-two-checks
    /// shape, where the case no check owns reports nothing.
    #[test]
    fn a_foreign_child_is_rejected_and_still_leaves_the_element_incomplete() {
        // Sorted, because insertion order here is not the order a user sees:
        // `validate_bytes` re-sorts the whole report into document order, so
        // pinning the raw order would couple this test to an internal detail.
        let mut rules: Vec<_> = findings("\n  <somethingElse/>\n")
            .into_iter()
            .map(|(r, _)| r)
            .collect();
        rules.sort_unstable();
        assert_eq!(
            rules,
            vec![
                "ocf.encryption.child_not_allowed",
                "ocf.encryption.incomplete_content",
            ],
            "both halves must fire"
        );
    }

    /// The namespace is load-bearing: `<EncryptedData>` in no namespace is a
    /// different element from `xenc:EncryptedData`, and matching on the local
    /// name alone would accept it. epubcheck's grammar names the namespace,
    /// so this is parity and not strictness for its own sake.
    #[test]
    fn an_unnamespaced_encrypted_data_does_not_satisfy_the_model() {
        let mut rules: Vec<_> = findings("<EncryptedData xmlns=\"\"/>")
            .into_iter()
            .map(|(r, _)| r)
            .collect();
        rules.sort_unstable();
        assert_eq!(
            rules,
            vec![
                "ocf.encryption.child_not_allowed",
                "ocf.encryption.incomplete_content",
            ]
        );
    }
}

#[cfg(test)]
mod original_length_tests {
    #[test]
    fn original_length_must_be_a_positive_integer() {
        for ok in ["1", "42", "007", "18446744073709551616"] {
            assert!(super::is_positive_integer(ok), "{ok}");
        }
        for bad in ["0", "00", "", "-1", "1.0", " 1", "abc"] {
            assert!(!super::is_positive_integer(bad), "{bad:?}");
        }
        assert!(super::is_zero("0") && super::is_zero("00"));
        assert!(!super::is_zero("") && !super::is_zero("10"));
    }
}

#[cfg(test)]
mod book_budget_tests {
    use super::{Ocf, check_resource_limits};
    use crate::ids::LIM_002;
    use crate::report::Report;
    use std::io::Write;

    fn container(entries: &[(&str, usize)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file("mimetype", stored).unwrap();
        z.write_all(b"application/epub+zip").unwrap();
        for (name, len) in entries {
            z.start_file(*name, stored).unwrap();
            z.write_all(&vec![b'x'; *len]).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// The style sheet every chapter links stays, whatever passes by.
    #[test]
    fn the_cache_lets_the_oldest_go() {
        let mut c = super::ReadCache::default();
        let quarter = super::MAX_READ_CACHE_BYTES / 4;
        c.insert("css", vec![1; quarter].into());
        for i in 0..20 {
            c.insert(&format!("chapter{i}"), vec![2; quarter].into());
            assert_eq!(c.get("css").map(|b| b.len()), Some(quarter), "{i}");
            assert!(c.bytes <= super::MAX_READ_CACHE_BYTES);
        }
        assert!(c.get("chapter19").is_some() && c.get("chapter0").is_none());
        assert_eq!(c.entries.len(), c.by_age.len());
        c.insert("huge", vec![3; super::MAX_READ_CACHE_BYTES + 1].into());
        assert!(c.get("huge").is_some() && c.get("css").is_none());
        c.insert("next", vec![4; 1].into());
        assert_eq!((c.entries.len(), c.bytes), (1, 1));
    }

    /// A file that changes, or a disk that fails, is not a broken book.
    #[test]
    fn a_failed_read_is_no_finding() {
        let path = std::env::temp_dir().join(format!("epubveri-watch-{}", std::process::id()));
        std::fs::write(&path, container(&[("a", 10)])).unwrap();
        let watch = super::Source::open(&path).unwrap().watch().unwrap();
        assert!(watch.finish().is_ok());
        let past_the_end = std::io::Error::from(std::io::ErrorKind::UnexpectedEof);
        assert!(watch.note::<()>(Err(past_the_end)).is_err());
        assert!(watch.finish().is_ok(), "the archive's own fault");
        let unplugged = std::io::Error::from_raw_os_error(5);
        assert!(watch.note::<()>(Err(unplugged)).is_err());
        assert_eq!(watch.finish().unwrap_err().raw_os_error(), Some(5));
        std::fs::write(&path, b"shorter").unwrap();
        assert!(watch.finish().is_err(), "rewritten");
        std::fs::remove_file(&path).unwrap();
    }

    /// The budget is charged once per entry on its first read; once it is
    /// spent, a new entry is refused and reported by name, and an entry
    /// already read stays readable.
    #[test]
    fn a_spent_budget_refuses_new_entries_only() {
        let bytes = container(&[("a", 10), ("b", 10), ("c", 10)]);
        let mut report = Report::default();
        let mut ocf: Ocf = super::open(bytes, &mut report).expect("opens");
        // `open` has read `mimetype` already; the budget counts from there.
        ocf.book_budget = ocf.read_total + 15;
        assert!(ocf.read("a").is_some());
        assert!(ocf.read("a").is_some(), "a second read is free");
        assert!(ocf.read("b").is_some(), "10 more read, under 15: admitted");
        assert!(ocf.read("c").is_none(), "20 more read, past 15: refused");
        assert!(ocf.read("a").is_some(), "already read, still readable");
        assert!(ocf.read("c").is_none());
        assert!(ocf.read("absent").is_none());
        let mut report = Report::default();
        check_resource_limits(&ocf, &mut report);
        let hits: Vec<_> = report
            .messages
            .iter()
            .filter(|m| m.id == LIM_002)
            .map(|m| m.location.clone())
            .collect();
        assert_eq!(hits.len(), 1, "c alone, once, by name: {hits:?}");
    }
}

#[cfg(test)]
mod unterminated_tag_tests {
    use super::{parse_xml, unterminated_element_message};

    fn hint(body: &str) -> Option<String> {
        let xml = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
             <head><title>t</title></head>\n<body>\n{body}\n</body></html>"
        );
        let err = parse_xml(&xml).expect_err("must not parse");
        unterminated_element_message(&xml, &err, true)
    }

    /// JSWolf, MobileRead #174: one unterminated `<hr>` at line 81 drew 74
    /// identical errors from epubcheck and one from us — and both tools
    /// pointed at line 157, the `</body>` where the parse finally failed,
    /// rather than at the tag the author has to fix.
    #[test]
    fn the_message_names_the_line_the_element_was_opened_on() {
        // `<hr>` is on line 4 of the document built above.
        let h = hint("<p>a</p>\n<hr>\n<p>b</p>").expect("a message");
        assert!(h.contains("line 5"), "got {h}");
        assert!(h.contains("XHTML requires <hr/>"), "got {h}");
    }

    /// A self-closed sibling earlier in the file opens nothing, and a
    /// correctly matched pair must not be mistaken for the culprit — the two
    /// ways a naive "find the first `<hr`" would pick the wrong line.
    #[test]
    fn earlier_self_closed_and_matched_tags_are_not_the_culprit() {
        // `<hr/>` line 4, `<p>` line 5, the unclosed `<hr>` line 6.
        let h = hint("<hr/>\n<p>a</p>\n<hr>\n<p>b</p>").expect("a message");
        assert!(h.contains("line 6"), "got {h}");

        let h = hint("<div><p>a</p></div>\n<div>\n<p>b</p>").expect("a message");
        assert!(h.contains("line 5"), "got {h}");
        // Not a void element, so no XHTML advice - the fix is a close tag.
        assert!(!h.contains("XHTML requires"), "got {h}");
    }

    /// Doitsu, MobileRead #177. roxmltree renders this as `expected 'p' tag,
    /// not 'body'`, which names neither as an end tag and so reads as if a
    /// `<p>` element were wanted where `<body>` sits — backwards. Both end
    /// tags must appear as end tags, and the library's phrasing must not
    /// survive anywhere in the sentence.
    #[test]
    fn an_unexpected_close_tag_is_described_as_a_missing_end_tag() {
        // `<p>` opens on line 4 and is never closed; `</body>` is line 5.
        let h = hint("<p>Lorem ipsum<p>").expect("a message");
        assert_eq!(h, "unclosed <p> at line 4; expected </p> but found </body>");
        assert!(!h.contains("tag, not"), "library wording leaked: {h}");
    }

    /// The opener scan is best-effort, and when it finds nothing the rest of
    /// the sentence still has to stand on its own — that fallback is where
    /// the library's wording used to come back.
    #[test]
    fn the_pair_is_named_even_when_the_opening_line_cannot_be_found() {
        // A close tag for an element that was never opened at all: nothing
        // for the scan to count, so there is no line to name.
        let xml = "<html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
                   <head><title>t</title></head>\n<body></p>\n</body></html>";
        let err = parse_xml(xml).expect_err("must not parse");
        let h = unterminated_element_message(xml, &err, true).expect("a message");
        assert_eq!(h, "found </p>, but no <p> is open here (expected </body>)");
    }

    /// An OPF's or NCX's `<meta>` left open has content to close: it is no
    /// void element there, and "XHTML requires <meta/>" would name the wrong
    /// language and the wrong repair.
    #[test]
    fn a_meta_left_open_outside_xhtml_gets_no_xhtml_advice() {
        let xml = "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\">\n\
                   <head><meta name=\"dtb:uid\" content=\"x\">\n</head></ncx>";
        let err = parse_xml(xml).expect_err("must not parse");
        let h = unterminated_element_message(xml, &err, false).expect("a message");
        assert!(h.ends_with("expected </meta> but found </head>"), "got {h}");
        assert!(!h.contains("XHTML"), "got {h}");
    }
}

#[cfg(test)]
mod parse_error_detail_tests {
    use super::{parse_error_detail, parse_xml};

    fn detail(body: &str) -> String {
        let xml = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
             <head><title>t</title></head>\n<body>\n{body}\n</body></html>"
        );
        let err = parse_xml(&xml).expect_err("must not parse");
        parse_error_detail(&xml, &err, true)
    }

    /// epub-test-books' `charref-*` sets: the reference is well formed, the
    /// code point is not a `Char` (XML 1.0 § 2.2). roxmltree calls it a
    /// malformed *entity* reference; we name the reference and the reason.
    #[test]
    fn a_character_reference_to_an_illegal_code_point_is_named() {
        assert_eq!(
            detail("<p>A lone surrogate: &#xD800;</p>"),
            "character reference '&#xD800;' names U+D800, a surrogate, which XML does not allow as a character"
        );
        assert_eq!(
            detail("<p>&#57343;</p>"),
            "character reference '&#57343;' names U+DFFF, a surrogate, which XML does not allow as a character"
        );
        assert_eq!(
            detail("<p>&#x110000;</p>"),
            "character reference '&#x110000;' is above U+10FFFF, the last Unicode code point"
        );
        assert_eq!(
            detail("<p>&#99999999999999999999;</p>"),
            "character reference '&#99999999999999999999;' is above U+10FFFF, the last Unicode code point"
        );
        assert_eq!(
            detail("<p>&#0;</p>"),
            "character reference '&#0;' names U+0000, which XML does not allow as a character"
        );
        assert_eq!(
            detail("<p>&#xFFFE;</p>"),
            "character reference '&#xFFFE;' names U+FFFE, which XML does not allow as a character"
        );
    }

    /// A reference that really is malformed keeps the library's wording,
    /// which is right for it.
    #[test]
    fn a_malformed_reference_keeps_the_library_wording() {
        for body in ["<p>&#zz;</p>", "<p>&#;</p>", "<p>&#38</p>", "<p>&#X41;</p>"] {
            let d = detail(body);
            assert!(d.starts_with("malformed entity reference"), "{body}: {d}");
        }
    }

    /// epub-test-books' `pi-target-xml-*` sets: XML 1.0 [17] reserves the
    /// target in any case.
    #[test]
    fn a_reserved_processing_instruction_target_is_named() {
        assert_eq!(
            detail("<?XML ?>"),
            "processing instruction target 'XML' is reserved: XML forbids 'xml' in any case as a target"
        );
        assert_eq!(
            detail("<?XmL a?>"),
            "processing instruction target 'XmL' is reserved: XML forbids 'xml' in any case as a target"
        );
    }

    /// An end tag that names nothing open says so; one that names an open
    /// ancestor keeps the plain pair.
    #[test]
    fn a_stray_end_tag_is_named_as_the_stray_one() {
        assert_eq!(
            detail("<div>a</p></div>"),
            "found </p>, but no <p> is open here (expected </div>)"
        );
        assert_eq!(
            detail("<div class=\"e\"/><p>a</p></div>"),
            "found </div>, but no <div> is open here (expected </body>)"
        );
        // An element that really is never closed is still named with its line.
        assert_eq!(
            detail("<div>\n<div>a</p></div>"),
            "unclosed <div> at line 4; found </p>, but no <p> is open here (expected </div>)"
        );
        assert_eq!(
            detail("<p><i><b>X</i></b></p>"),
            "expected </b> but found </i>"
        );
    }

    /// Any other bad name is not a reserved target.
    #[test]
    fn another_invalid_name_keeps_the_library_wording() {
        let d = detail("<p 1a=\"x\">b</p>");
        assert!(!d.contains("reserved"), "{d}");
    }
}

#[cfg(test)]
mod xml_error_kind_tests {
    use super::parse_xml;
    use crate::report::XmlErrorKind as K;

    fn kind(xml: &str, xhtml: bool) -> (K, Vec<String>) {
        let err = parse_xml(xml).expect_err("must not parse");
        err.kind(xml, xhtml)
    }

    fn xhtml(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
             <head><title>t</title></head>\n<body>\n{body}\n</body></html>"
        )
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// XML 1.0's "Legal Character" constraint and `PITarget`, enforced by
    /// roxmltree since 0.21.3. Before that, all five parsed, and the book was
    /// called valid. A repeated `xmlns` keeps the wording of the scan that
    /// preceded the parser's own check.
    #[test]
    fn illegal_character_references_and_xml_pi_targets_do_not_parse() {
        for r in ["&#xD800;", "&#57343;", "&#x110000;"] {
            let doc = xhtml(&format!("<p>{r}</p>"));
            assert_eq!(kind(&doc, true), (K::EntityReference, vec![]), "{r}");
        }
        for pi in ["<?XML a?>", "<?XmL a?>"] {
            let doc = xhtml(&format!("<p>x{pi}</p>"));
            assert_eq!(kind(&doc, true).0, K::Syntax, "{pi}");
        }
        assert!(parse_xml(&xhtml("<p>x<?xml-foo a?></p>")).is_ok());
        let twice = "<html xmlns=\"urn:a\" xmlns=\"urn:a\"/>";
        let err = parse_xml(twice).expect_err("must not parse");
        assert_eq!(
            err.to_string(),
            "attribute 'xmlns' at 1:21 is already defined"
        );
    }

    /// The six shapes epubsana asked about (2026-12-05), each to its kind
    /// and names.
    #[test]
    fn the_six_shapes_epubsana_measured() {
        let lead = format!("\n{}", xhtml("<p>a</p>"));
        assert_eq!(kind(&lead, true), (K::XmlDeclarationMisplaced, vec![]));

        let twice = "<html xmlns=\"http://www.w3.org/1999/xhtml\" \
                     xmlns=\"http://www.w3.org/1999/xhtml\"><head/></html>";
        assert_eq!(
            kind(twice, true),
            (K::DuplicateAttribute, names(&["xmlns"]))
        );

        assert_eq!(
            kind(&xhtml("<div>a</p></div>"), true),
            (K::EndTagUnmatched, names(&["div", "p"]))
        );
        assert_eq!(
            kind(&xhtml("<p><i><b>X</i></b></p>"), true),
            (K::EndTagMismatch, names(&["b", "i"]))
        );
        assert_eq!(
            kind(&xhtml("<!-- a -- b --><p>a</p>"), true),
            (K::InvalidComment, vec![])
        );
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\">\
                   <ns0:metadata/></package>";
        assert_eq!(kind(opf, false), (K::UnknownPrefix, names(&["ns0"])));
    }

    /// `EndTagUnmatched` is claimed only where the text proves it: an end tag
    /// that names an open ancestor, at any distance, is `EndTagMismatch`, and
    /// so is one whose open elements an entity may have changed.
    #[test]
    fn an_end_tag_that_names_no_open_element_is_its_own_kind() {
        let unmatched = |body: &str, e: &str, f: &str| {
            assert_eq!(
                kind(&xhtml(body), true),
                (K::EndTagUnmatched, names(&[e, f])),
                "{body}"
            );
        };
        let mismatch = |body: &str, e: &str, f: &str| {
            assert_eq!(
                kind(&xhtml(body), true),
                (K::EndTagMismatch, names(&[e, f])),
                "{body}"
            );
        };
        unmatched("<div class=\"empty\"/><p>a</p></div>", "body", "div");
        unmatched("<p>a</p></p>", "body", "p");
        unmatched("<p>\u{fc}\u{1f600}</P></p>", "p", "P");
        unmatched("<p>a</i\n></p>", "p", "i");
        // Markup that is not markup opens nothing.
        unmatched("<!-- <i> --><p>a</i></p>", "p", "i");
        unmatched("<p><![CDATA[<i>]]></i></p>", "p", "i");
        unmatched("<p><?x <i>?></i></p>", "p", "i");
        unmatched("<p title=\"a>\">b</i></p>", "p", "i");
        // The prefix is part of the name.
        unmatched(
            "<x:i xmlns:x=\"http://www.w3.org/1999/xhtml\"><p>a</i></p></x:i>",
            "p",
            "i",
        );

        mismatch("<p><i><b>X</i></b></p>", "b", "i");
        mismatch("<div\n class=\"a\"><p>a</div>", "p", "div");
        mismatch("<p>a", "p", "body");

        let dtd = |value: &str, body: &str| {
            format!("<!DOCTYPE r [<!ENTITY e \"{value}\">]><r>{body}</r>")
        };
        assert_eq!(kind(&dtd("t", "&e;</b>"), false).0, K::EndTagUnmatched);
        for value in ["<b/>", "&#60;b/>"] {
            assert_eq!(
                kind(&dtd(value, "&e;</b>"), false).0,
                K::EndTagMismatch,
                "{value}"
            );
        }
        assert_eq!(
            kind(&dtd("<a></b></a>", "<b>&e;</b>"), false).0,
            K::EndTagMismatch
        );
    }

    /// epubsana's first ask: an unclosed void element is its own kind in
    /// XHTML, so the void list stays here, and only in XHTML.
    #[test]
    fn a_void_element_left_open_is_its_own_kind_in_xhtml_only() {
        assert_eq!(
            kind(&xhtml("<p>a<hr>b</p>"), true),
            (K::VoidElementUnclosed, names(&["hr"]))
        );
        let ncx = "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\">\
                   <head><meta name=\"a\" content=\"b\"></head></ncx>";
        assert_eq!(
            kind(ncx, false),
            (K::EndTagMismatch, names(&["meta", "head"]))
        );
    }

    /// The parser keeps only `lang` for a repeated `xml:lang`; the name as
    /// written is read at the position, which is the second occurrence.
    #[test]
    fn a_repeated_attribute_is_named_as_written() {
        let xml = xhtml("<p xml:lang=\"en\" class=\"a\" xml:lang=\"en\">a</p>");
        assert_eq!(
            kind(&xml, true),
            (K::DuplicateAttribute, names(&["xml:lang"]))
        );

        let xml = xhtml("<p class=\"a\"\n   class=\"b\">ü</p>");
        let err = parse_xml(&xml).expect_err("must not parse");
        assert_eq!(
            err.kind(&xml, true),
            (K::DuplicateAttribute, names(&["class"]))
        );
        // The position is the second `class`, on the line after the first.
        assert_eq!((err.pos().row, err.pos().col), (6, 4));

        let xml = "<a xmlns:x=\"u\" xmlns:x=\"v\"/>";
        assert_eq!(
            kind(xml, false),
            (K::DuplicateAttribute, names(&["xmlns:x"]))
        );
    }

    #[test]
    fn the_remaining_kinds() {
        assert_eq!(kind("<a>", false), (K::UnexpectedEnd, vec![]));
        assert_eq!(kind("", false), (K::NoRoot, vec![]));
        assert_eq!(kind("<a b=\"<\"/>", false), (K::Syntax, vec![]));
        assert_eq!(
            kind("<a>&foo;</a>", false),
            (K::EntityReference, names(&["foo"]))
        );
        assert_eq!(kind("<a>&#0;</a>", false), (K::EntityReference, vec![]));
        assert_eq!(
            kind("<a xmlns:xml=\"http://example.com/\"/>", false),
            (K::ReservedNamespace, vec![])
        );
        let deep = "<a>".repeat(crate::xmlguard::MAX_XML_DEPTH + 10);
        assert_eq!(kind(&deep, false), (K::Refused, vec![]));
    }

    /// The spellings are a contract, and `ALL` holds each kind once.
    #[test]
    fn every_kind_has_one_distinct_spelling() {
        let mut seen: Vec<&str> = K::ALL.iter().map(|k| k.as_str()).collect();
        let n = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), n);
        assert_eq!(n, 13);
    }
}

#[cfg(test)]
mod unreadable_header_tests {
    use crate::report::Report;

    /// A local file header naming `name` with an extra field of `extra`
    /// bytes, then padding: long enough for epubcheck's 58-byte read, with no
    /// end-of-central-directory record, so no archive reader can open it.
    fn broken(sig: &[u8; 4], name: &[u8], extra: &[u8]) -> Vec<u8> {
        let mut b = sig.to_vec();
        b.extend([10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend([0; 4]);
        b.extend(20u32.to_le_bytes());
        b.extend(20u32.to_le_bytes());
        b.extend((name.len() as u16).to_le_bytes());
        b.extend((extra.len() as u16).to_le_bytes());
        b.extend(name);
        b.extend(extra);
        b.extend(b"application/epub+zip");
        b.extend([0; 80]);
        b
    }

    fn ids(bytes: Vec<u8>) -> Vec<&'static str> {
        let mut report = Report::new();
        assert!(super::open(bytes, &mut report).is_none(), "must not open");
        let mut v: Vec<_> = report.messages.iter().map(|m| m.id).collect();
        v.sort();
        v
    }

    /// Each case measured against epubcheck 5.4.0, one file apiece: the raw
    /// header is judged even when the archive cannot be read.
    #[test]
    fn a_container_that_will_not_open_still_has_its_header_judged() {
        let pk = b"PK\x03\x04";
        assert_eq!(ids(broken(pk, b"mimetypeX", b"")), ["PKG-006", "PKG-008"]);
        assert_eq!(ids(broken(pk, b"mimetypX", b"")), ["PKG-006", "PKG-008"]);
        assert_eq!(
            ids(broken(pk, b"mimetype", b"\x01\x02\x03\x04")),
            ["PKG-005", "PKG-008"]
        );
        assert_eq!(ids(broken(pk, b"mimetype", b"")), ["PKG-008"]);
        // epubcheck tests `header[0] != 'P' && header[1] != 'K'`, so one
        // matching byte of the signature is enough to reach the rest of the
        // chain; "PX" is judged on its name like any "PK" header.
        assert_eq!(
            ids(broken(b"PX\x03\x04", b"mimetypeX", b"")),
            ["PKG-006", "PKG-008"]
        );
    }

    /// A two-entry book, with `patch` applied to its second central-directory
    /// header. What Java says is recorded from OpenJDK 27 through epubcheck 5.4.0.
    fn java_says(patch: impl Fn(&mut Vec<u8>, usize)) -> Option<String> {
        use std::io::Write;
        use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
        let mut w = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("mimetype", stored).unwrap();
        w.write_all(b"application/epub+zip").unwrap();
        w.start_file("a.xhtml", deflated).unwrap();
        w.write_all(b"<a/>").unwrap();
        let mut d = w.finish().unwrap().into_inner();
        let second = d.windows(4).rposition(|b| b == b"PK\x01\x02").unwrap();
        patch(&mut d, second);
        crate::ocf::java_end_header_error(&crate::ocf::Raw::Memory(&d))
    }

    /// Grow the central directory by `data`, placed after the entry's name.
    fn insert_after_name(d: &mut Vec<u8>, entry: usize, data: &[u8]) {
        let name = usize::from(u16::from_le_bytes([d[entry + 28], d[entry + 29]]));
        let at = entry + 46 + name;
        d.splice(at..at, data.iter().copied());
        let end = d.windows(4).rposition(|b| b == b"PK\x05\x06").unwrap();
        let size = u32::from_le_bytes([d[end + 12], d[end + 13], d[end + 14], d[end + 15]]);
        d[end + 12..end + 16].copy_from_slice(&(size + data.len() as u32).to_le_bytes());
    }

    #[test]
    fn the_central_directory_is_judged_as_java_judges_it() {
        assert_eq!(java_says(|_, _| {}), None);
        let says = |patch: fn(&mut Vec<u8>, usize), want: &str| {
            assert_eq!(java_says(patch).as_deref(), Some(want));
        };
        says(|d, e| d[e + 3] = 9, "invalid CEN header (bad signature)");
        says(|d, e| d[e + 8] |= 1, "invalid CEN header (encrypted entry)");
        says(
            |d, e| d[e + 10] = 99,
            "invalid CEN header (bad compression method: 99)",
        );
        says(
            |d, e| d[e + 29] = 0xEE,
            "invalid CEN header (bad header size)",
        );
        says(
            |d, e| d[e + 46] = 0xE9,
            "invalid CEN header (bad entry name or comment)",
        );
        says(
            |d, e| {
                d[e + 32] = 1;
                insert_after_name(d, e, &[0xE9]);
            },
            "invalid CEN header (bad entry name or comment)",
        );
        // Capitalised, so PKG-008 and not PKG-027.
        says(
            |d, e| d[e + 24..e + 28].copy_from_slice(&[0xFF; 4]),
            "Invalid CEN header (invalid zip64 extra len size)",
        );
        says(
            |d, e| {
                d[e + 30] = 9;
                insert_after_name(d, e, &[1, 0, 5, 0, 0, 0, 0, 0, 0]);
            },
            "Invalid CEN header (invalid zip64 extra data field size)",
        );
        // A short trailing extra is ignored.
        assert_eq!(
            java_says(|d, e| {
                d[e + 30] = 3;
                insert_after_name(d, e, &[1, 2, 3]);
            }),
            None
        );
    }
}

/// `container.xml` as epubcheck judges it: the schema for the version the
/// book is validated as, its Schematron rules, and the conditions under which
/// either runs. Every case here was measured against epubcheck 5.4.0, one
/// book apiece, on books otherwise clean in both tools.
#[cfg(test)]
mod container_document_tests {
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    const NS: &str = "xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\" \
                      xmlns:rendition=\"http://www.idpf.org/2013/rendition\"";
    const RF: &str =
        "<rootfile full-path=\"OEBPS/p.opf\" media-type=\"application/oebps-package+xml\"/>";

    fn book(version: &str, container: &str, extra: &[(&str, &str)]) -> Vec<u8> {
        let opf = if version == "3.0" {
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\">\
             <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
             <dc:identifier id=\"id\">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>\
             <dc:title>T</dc:title><dc:language>en</dc:language>\
             <meta property=\"dcterms:modified\">2020-01-01T00:00:00Z</meta></metadata>\
             <manifest><item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\
             <item id=\"c\" href=\"c.xhtml\" media-type=\"application/xhtml+xml\"/></manifest>\
             <spine><itemref idref=\"c\"/></spine></package>"
        } else {
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"2.0\" unique-identifier=\"id\">\
             <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
             <dc:identifier id=\"id\">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>\
             <dc:title>T</dc:title><dc:language>en</dc:language></metadata>\
             <manifest><item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\
             <item id=\"c\" href=\"c.xhtml\" media-type=\"application/xhtml+xml\"/></manifest>\
             <spine toc=\"ncx\"><itemref idref=\"c\"/></spine></package>"
        };
        const NAV: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
            <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\
            <head><title>n</title></head><body><nav epub:type=\"toc\"><ol>\
            <li><a href=\"c.xhtml\">c</a></li></ol></nav></body></html>";
        const NCX: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
            <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head>\
            <meta name=\"dtb:uid\" content=\"urn:uuid:12345678-1234-1234-1234-123456789abc\"/></head>\
            <docTitle><text>T</text></docTitle><navMap><navPoint id=\"n\" playOrder=\"1\">\
            <navLabel><text>c</text></navLabel><content src=\"c.xhtml\"/></navPoint></navMap></ncx>";
        let ch = if version == "3.0" {
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><!DOCTYPE html>\
             <html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>c</title></head>\
             <body><p>c</p></body></html>"
        } else {
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>c</title></head>\
             <body><p>c</p></body></html>"
        };
        let mut buf = Vec::new();
        {
            let mut z = ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file(
                "mimetype",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(b"application/epub+zip").unwrap();
            let o = SimpleFileOptions::default();
            let mut files = vec![
                ("META-INF/container.xml", container),
                ("OEBPS/p.opf", opf),
                ("OEBPS/c.xhtml", ch),
                if version == "3.0" {
                    ("OEBPS/nav.xhtml", NAV)
                } else {
                    ("OEBPS/toc.ncx", NCX)
                },
            ];
            files.extend_from_slice(extra);
            for (name, body) in files {
                z.start_file(name, o).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    fn ids(version: &str, container: &str, extra: &[(&str, &str)]) -> Vec<&'static str> {
        let mut v: Vec<_> = crate::validate_bytes(book(version, container, extra))
            .messages
            .iter()
            .map(|m| m.id)
            .collect();
        v.sort();
        v
    }

    fn c(attrs: &str, body: &str) -> String {
        format!("<?xml version=\"1.0\"?><container {attrs} {NS}>{body}</container>")
    }

    /// A `full-path` starting with `/` is RSC-026, and the package it names
    /// from the container root is still read: "not found" was false
    /// (epub-test-books `rootfile-full-path-absolute`, `rootfile-absolute-path`).
    #[test]
    fn a_root_absolute_full_path_is_rsc026_and_read_on() {
        let x = c(
            "version=\"1.0\"",
            &format!(
                "<rootfiles>{}</rootfiles>",
                RF.replace("full-path=\"", "full-path=\"/")
            ),
        );
        for version in ["2.0", "3.0"] {
            assert_eq!(ids(version, &x, &[]), ["RSC-026"], "{version}");
        }
    }

    /// EPUB 3.3: a container `link` href must be a path-relative-scheme-less
    /// URL (epub-test-books `container-link-href-absolute`).
    #[test]
    fn a_container_link_href_must_be_path_relative() {
        let rules = |href: &str| -> Vec<&'static str> {
            let x = c(
                "version=\"1.0\"",
                &format!(
                    "<rootfiles>{RF}</rootfiles><links><link href=\"{href}\" rel=\"related\"/></links>"
                ),
            );
            crate::validate_bytes(book("3.0", &x, &[]))
                .messages
                .iter()
                .filter_map(|m| m.rule)
                .filter(|r| *r == "ocf.container.link_href_not_path_relative")
                .collect()
        };
        assert!(rules("OEBPS/p.opf").is_empty());
        assert!(
            rules("../x.xml").is_empty(),
            "a path-relative URL, if one that leaves the root"
        );
        for bad in ["/OEBPS/p.opf", "//host/x", "http://example.com/x"] {
            assert_eq!(rules(bad).len(), 1, "{bad}");
        }
    }

    #[test]
    fn the_baselines_are_clean_in_both_versions() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        assert_eq!(ids("3.0", &x, &[]), Vec::<&str>::new());
        assert_eq!(ids("2.0", &x, &[]), Vec::<&str>::new());
    }

    /// Both fix `version` at "1.0": EPUB 3.3's schema, and OCF 2.0.1 § 3.5.1
    /// ("The "version="1.0"" attribute MUST be included") with its Appendix A.
    /// This test said OCF 2.0.1 takes any value until 2026-11-13; epubcheck's
    /// 2.0 schema does. Neither takes a missing one.
    #[test]
    fn the_version_attribute_is_one_point_zero_in_both_versions() {
        let v2 = c("version=\"2.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        assert_eq!(ids("3.0", &v2, &[]), ["RSC-005"]);
        assert_eq!(ids("2.0", &v2, &[]), ["RSC-005"]);
        let none = c("", &format!("<rootfiles>{RF}</rootfiles>"));
        assert_eq!(ids("3.0", &none, &[]), ["RSC-005"]);
        assert_eq!(ids("2.0", &none, &[]), ["RSC-005"]);
    }

    /// OCF 2.0.1 §§ 3.5.2, 3.5.3 and 3.5.6. EPUB 3.3 § 4.2.6.3.4 makes the
    /// `metadata.xml` one a SHOULD.
    #[test]
    fn ocf2_meta_files_follow_their_clauses() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        const ODF: &str = "<?xml version=\"1.0\"?><manifest:manifest \
            xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\"/>";
        for (file, body, want) in [
            (
                "META-INF/manifest.xml",
                "<?xml version=\"1.0\"?><files/>",
                1,
            ),
            (
                "META-INF/manifest.xml",
                "<?xml version=\"1.0\"?><manifest>",
                1,
            ),
            ("META-INF/manifest.xml", ODF, 0),
            (
                "META-INF/metadata.xml",
                "<?xml version=\"1.0\"?><metadata/>",
                1,
            ),
            (
                "META-INF/metadata.xml",
                "<?xml version=\"1.0\"?><m:metadata xmlns:m=\"urn:x\"><title/></m:metadata>",
                1,
            ),
            (
                "META-INF/metadata.xml",
                "<?xml version=\"1.0\"?><metadata xmlns=\"urn:x\"><title/></metadata>",
                0,
            ),
            ("META-INF/rights.xml", "<?xml version=\"1.0\"?><rights>", 1),
            ("META-INF/rights.xml", "<?xml version=\"1.0\"?><rights/>", 0),
        ] {
            let got = ids("2.0", &x, &[(file, body)]);
            assert_eq!(
                got.iter().filter(|i| **i == "RSC-005").count(),
                want,
                "{file} {body}: {got:?}"
            );
            let got = ids("3.0", &x, &[(file, body)]);
            assert!(!got.contains(&"RSC-005"), "{file} {body}: {got:?}");
            let warned = usize::from(want == 1 && file.ends_with("metadata.xml"));
            assert_eq!(
                got.iter().filter(|i| **i == "RSC-017").count(),
                warned,
                "{file} {body}: {got:?}"
            );
        }
    }

    /// SPEC-005, EPUB 3.3 § 4.2.3 and OCF 2.0.1 § 3.3: a file name of more
    /// than 255 bytes, once per name however many files sit under it.
    #[test]
    fn a_file_name_over_255_bytes_is_spec_005() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        let long = "a".repeat(256);
        let ok = "a".repeat(251); // + ".css" = 255 bytes
        for v in ["2.0", "3.0"] {
            let two = [
                (format!("OEBPS/{long}/x.css"), "p{}"),
                (format!("OEBPS/{long}/y.css"), "p{}"),
            ];
            let two: Vec<(&str, &str)> = two.iter().map(|(a, b)| (a.as_str(), *b)).collect();
            assert_eq!(
                ids(v, &x, &two)
                    .iter()
                    .filter(|i| **i == "SPEC-005")
                    .count(),
                1
            );
            let fine = format!("OEBPS/{ok}.css");
            assert!(!ids(v, &x, &[(fine.as_str(), "p{}")]).contains(&"SPEC-005"));
        }
    }

    /// SPEC-004, EPUB 3.3 § 4.3.2 and OCF 2.0.1 § 4: the local header's
    /// "version needed to extract" is 10, 20 or 45.
    #[test]
    fn version_needed_outside_10_20_45_is_spec_004() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        for v in ["2.0", "3.0"] {
            let mut b = book(v, &x, &[]);
            assert!(crate::ocf::bad_version_needed(&crate::ocf::Raw::Memory(&b)).is_empty());
            // The last local header in the file is `toc.ncx`/`nav.xhtml`'s:
            // patch its version-needed field to 63.
            let lh = b
                .windows(4)
                .rposition(|w| w == [0x50, 0x4B, 0x03, 0x04])
                .unwrap();
            b[lh + 4..lh + 6].copy_from_slice(&63u16.to_le_bytes());
            let got = crate::ocf::bad_version_needed(&crate::ocf::Raw::Memory(&b));
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].1, 63);
            assert_eq!(
                crate::validate_bytes(b)
                    .messages
                    .iter()
                    .filter(|m| m.id == "SPEC-004")
                    .count(),
                1
            );
        }
    }

    /// SPEC-007, ZIP application note § 4.3.9.1 (EPUB 3.3 § 4.3.2, OCF
    /// 2.0.1 § 4): bit 3 set and no data descriptor after the data. A
    /// streamed archive, which writes real descriptors, stays clean.
    #[test]
    fn bit_3_without_a_data_descriptor_is_spec_007() {
        use crate::ocf::{ZipFault, zip_structure_faults};
        use std::io::Write;
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        for v in ["2.0", "3.0"] {
            let mut b = book(v, &x, &[]);
            assert!(zip_structure_faults(&crate::ocf::Raw::Memory(&b)).is_empty());
            // Set bit 3 on the last entry, in both its headers.
            let lh = b
                .windows(4)
                .rposition(|w| w == [0x50, 0x4B, 0x03, 0x04])
                .unwrap();
            let cd = b
                .windows(4)
                .rposition(|w| w == [0x50, 0x4B, 0x01, 0x02])
                .unwrap();
            b[lh + 6] |= 0x08;
            b[cd + 8] |= 0x08;
            let got = zip_structure_faults(&crate::ocf::Raw::Memory(&b));
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].1, ZipFault::MissingDataDescriptor);
            let ids: Vec<_> = crate::validate_bytes(b)
                .messages
                .iter()
                .map(|m| m.id)
                .collect();
            assert_eq!(
                ids.iter().filter(|i| **i == "SPEC-007").count(),
                1,
                "{ids:?}"
            );
        }
        let mut streamed = zip::ZipWriter::new_stream(Vec::new());
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        streamed.start_file("a.txt", deflated).unwrap();
        streamed.write_all(b"hello hello hello").unwrap();
        let streamed = streamed.finish().unwrap().into_inner();
        assert!(streamed.windows(4).any(|w| w == [0x50, 0x4B, 0x07, 0x08]));
        assert!(zip_structure_faults(&crate::ocf::Raw::Memory(&streamed)).is_empty());
    }

    /// SPEC-008, ZIP application note § 4.3.2 (EPUB 3.3 § 4.3.2, OCF 2.0.1
    /// § 4): a central directory header that points at no local header,
    /// after the one shift every reader applies.
    #[test]
    fn a_central_header_with_no_local_header_is_spec_008() {
        use crate::ocf::{ZipFault, zip_structure_faults};
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        for v in ["2.0", "3.0"] {
            let b = book(v, &x, &[]);
            // A whole prefix moves every header alike: readers shift, clean.
            let mut prefixed = vec![0u8; 100];
            prefixed.extend_from_slice(&b);
            assert!(zip_structure_faults(&crate::ocf::Raw::Memory(&prefixed)).is_empty());
            // 22 bytes inside `mimetype`'s data move every header after it,
            // but not `mimetype`'s own: it alone is lost.
            let mut grown = b[..40].to_vec();
            grown.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
            grown.extend_from_slice(&[0u8; 18]);
            grown.extend_from_slice(&b[40..]);
            assert_eq!(
                zip_structure_faults(&crate::ocf::Raw::Memory(&grown)),
                [("mimetype".to_string(), ZipFault::NoLocalHeader)]
            );
            let ids: Vec<_> = crate::validate_bytes(grown)
                .messages
                .iter()
                .map(|m| m.id)
                .collect();
            assert_eq!(
                ids.iter().filter(|i| **i == "SPEC-008").count(),
                1,
                "{ids:?}"
            );
            assert!(!ids.contains(&"PKG-008"), "{ids:?}");
        }
    }

    /// Structure the schema owns, which nothing reported before.
    #[test]
    fn the_schema_reports_what_the_content_model_forbids() {
        let rf_extra = RF.replace("/>", " foo=\"x\"/>");
        for body in [
            format!("<rootfiles>{rf_extra}</rootfiles>"),
            format!("<rootfiles foo=\"x\">{RF}</rootfiles>"),
            format!("<rootfiles>hello{RF}</rootfiles>"),
            format!("<rootfiles>{RF}</rootfiles><links/>"),
            format!("<rootfiles>{RF}</rootfiles><links><link href=\"x.xml\"/></links>"),
        ] {
            let x = c("version=\"1.0\"", &body);
            assert_eq!(ids("3.0", &x, &[]), ["RSC-005"], "{body}");
            assert_eq!(ids("2.0", &x, &[]), ["RSC-005"], "{body}");
        }
        let bad_layout = RF.replace("/>", " rendition:layout=\"bogus\"/>");
        let x = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{bad_layout}</rootfiles>"),
        );
        assert_eq!(ids("3.0", &x, &[]), ["RSC-005"]);
    }

    /// EPUB 3.3 § 4.2.6.3.1 and OCF 2.0.1 § 3.5.1: valid "after removing all
    /// elements and attributes from other namespaces". epubcheck 5.4.0
    /// reports these as RSC-005 (w3c/epubcheck#1754); we follow the
    /// specifications. An unqualified unknown attribute is still an error, a
    /// foreign element's content goes with it, and at EPUB 2 the rendition
    /// namespace is just another namespace.
    #[test]
    fn elements_and_attributes_from_other_namespaces_are_removed_first() {
        const EXT: &str = "xmlns:ext=\"https://example.org/ns\"";
        let rf_ext = RF.replace("/>", " ext:note=\"x\" xml:lang=\"en\"/>");
        for body in [
            format!("<rootfiles>{RF}</rootfiles><ext:note>hi<rootfile/></ext:note>"),
            format!("<ext:note/><rootfiles ext:note=\"x\">{RF}<ext:n/></rootfiles>"),
            format!("<rootfiles>{rf_ext}</rootfiles>"),
            format!(
                "<rootfiles>{RF}</rootfiles><links><ext:x/>\
                     <link href=\"x.xml\" rel=\"r\" ext:a=\"1\"/></links>"
            ),
        ] {
            let x = c(&format!("version=\"1.0\" ext:v=\"1\" {EXT}"), &body);
            assert_eq!(ids("3.0", &x, &[]), Vec::<&str>::new(), "{body}");
            if !body.contains("<links>") {
                assert_eq!(ids("2.0", &x, &[]), Vec::<&str>::new(), "{body}");
            }
        }
        let x = c(
            &format!("version=\"1.0\" {EXT}"),
            &format!(
                "<rootfiles><ext:n/>{}</rootfiles>",
                RF.replace("/>", " foo=\"x\"/>")
            ),
        );
        assert_eq!(ids("3.0", &x, &[]), ["RSC-005"]);
        let bad_layout = RF.replace("/>", " rendition:layout=\"bogus\"/>");
        let x = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{bad_layout}</rootfiles>"),
        );
        assert_eq!(ids("2.0", &x, &[]), Vec::<&str>::new());
        // Removing the only rootfile leaves nothing to validate: the package
        // document is never found.
        let x = c(
            &format!("version=\"1.0\" {EXT}"),
            "<rootfiles><ext:rootfile full-path=\"OEBPS/p.opf\" \
             media-type=\"application/oebps-package+xml\"/></rootfiles>",
        );
        assert_eq!(ids("3.0", &x, &[]), ["RSC-003"]);
    }

    /// SPEC-001: EPUB 3.3 § 4.2.6.3.2.1 and OCF 2.0.1 § 3.5.2 forbid
    /// encrypting `mimetype`, the six `META-INF` files and the package
    /// document; epubcheck 5.4.0 checks none of them. One finding per entry:
    /// an obfuscated package document is SPEC-001, not PKG-026 as well. A
    /// missing target stays RSC-007 alone.
    #[test]
    fn a_file_that_must_never_be_encrypted_is_spec_001() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        let enc = |uri: &str, alg: &str| {
            format!(
                "<?xml version=\"1.0\"?><encryption \
                 xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\" \
                 xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\">\
                 <enc:EncryptedData><enc:EncryptionMethod Algorithm=\"{alg}\"/>\
                 <enc:CipherData><enc:CipherReference URI=\"{uri}\"/></enc:CipherData>\
                 </enc:EncryptedData></encryption>"
            )
        };
        const OBF: &str = "http://www.idpf.org/2008/embedding";
        const AES: &str = "http://www.w3.org/2001/04/xmlenc#aes256-cbc";
        for version in ["3.0", "2.0"] {
            for uri in ["OEBPS/p.opf", "META-INF/container.xml", "mimetype"] {
                let e = enc(uri, AES);
                let got = ids(version, &x, &[("META-INF/encryption.xml", &e)]);
                assert_eq!(got, ["SPEC-001"], "{version} {uri}");
            }
            let e = enc("OEBPS/p.opf", OBF);
            let got = ids(version, &x, &[("META-INF/encryption.xml", &e)]);
            assert!(got.contains(&"SPEC-001"), "{version} {got:?}");
            assert!(!got.contains(&"PKG-026"), "{version} {got:?}");
            let e = enc("META-INF/rights.xml", AES);
            let got = ids(version, &x, &[("META-INF/encryption.xml", &e)]);
            assert_eq!(got, ["RSC-007"], "{version}");
        }
    }

    /// A wrong root is one RSC-005, and the entries are still read, as
    /// epubcheck's handler does: the font stays encrypted (RSC-004) and is not
    /// parsed.
    #[test]
    fn a_wrong_encryption_root_still_registers_its_entries() {
        let x = c("version=\"1.0\"", &format!("<rootfiles>{RF}</rootfiles>"));
        let e = "<?xml version=\"1.0\"?><encryptions \
                 xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\" \
                 xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\">\
                 <enc:EncryptedData><enc:EncryptionMethod \
                 Algorithm=\"http://www.w3.org/2001/04/xmlenc#aes256-cbc\"/>\
                 <enc:CipherData><enc:CipherReference URI=\"OEBPS/c.xhtml\"/>\
                 </enc:CipherData></enc:EncryptedData></encryptions>";
        let book = book("3.0", &x, &[("META-INF/encryption.xml", e)]);
        let r = crate::validate_bytes(book);
        let mut got: Vec<_> = r.messages.iter().map(|m| m.id).collect();
        got.sort();
        assert_eq!(got, ["RSC-004", "RSC-005"], "{:?}", r.messages);
    }

    /// The handler reads only container-namespace rootfiles, so a document in
    /// another namespace declares no package document: RSC-003, and the schema
    /// never runs. A missing package file is OPF-002 and stops it too.
    #[test]
    fn the_schema_runs_only_once_a_package_document_is_found() {
        let wrong_ns = format!(
            "<?xml version=\"1.0\"?><container version=\"2.0\" xmlns=\"urn:example:x\">\
             <rootfiles>{RF}</rootfiles></container>"
        );
        assert_eq!(ids("3.0", &wrong_ns, &[]), ["RSC-003"]);
        let gone = c(
            "version=\"2.0\"",
            "<rootfiles><rootfile full-path=\"OEBPS/gone.opf\" \
             media-type=\"application/oebps-package+xml\"/></rootfiles>",
        );
        assert_eq!(ids("3.0", &gone, &[]), ["OPF-002"]);
    }

    /// `rootfile[position() > 1]`: per `rootfiles`, over every rootfile. Two
    /// `rootfiles` elements are a schema error and no RSC-017; a second
    /// rootfile without a package media type still needs a selection
    /// attribute.
    #[test]
    fn rsc_017_counts_rootfiles_within_their_parent() {
        let two_parents = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{RF}</rootfiles><rootfiles>{RF}</rootfiles>"),
        );
        let got = ids("3.0", &two_parents, &[]);
        assert!(got.contains(&"RSC-005"), "{got:?}");
        assert!(!got.contains(&"RSC-017"), "{got:?}");
        let untyped_second = c(
            "version=\"1.0\"",
            &format!(
                "<rootfiles>{RF}<rootfile full-path=\"OEBPS/p.opf\" media-type=\"\"/></rootfiles>"
            ),
        );
        assert_eq!(ids("3.0", &untyped_second, &[]), ["RSC-005", "RSC-017"]);
    }

    /// The Schematron rules run on a single-rendition book too, and a
    /// mapping link is the one whose whole `rel` is `mapping`.
    #[test]
    fn the_container_schematron_runs_on_every_epub3_book() {
        let dup = RF.replace("/>", " rendition:accessMode=\"textual textual\"/>");
        let x = c("version=\"1.0\"", &format!("<rootfiles>{dup}</rootfiles>"));
        assert_eq!(ids("3.0", &x, &[]), ["RSC-005"]);
        const MAP: &str = "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"/>";
        let link = |rel: &str, mt: &str| {
            format!("<link href=\"map.xhtml\" rel=\"{rel}\" media-type=\"{mt}\"/>")
        };
        let html = link("mapping", "text/html");
        let x = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{RF}</rootfiles><links>{html}</links>"),
        );
        assert_eq!(ids("3.0", &x, &[("map.xhtml", MAP)]), ["RSC-005"]);
        let xh = link("mapping", "application/xhtml+xml");
        let x = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{RF}</rootfiles><links>{xh}{xh}</links>"),
        );
        assert_eq!(ids("3.0", &x, &[("map.xhtml", MAP)]), ["RSC-005"]);
        // `rel="mapping foo"` is no mapping link: its target is undeclared.
        let foo = link("mapping foo", "text/html");
        let x = c(
            "version=\"1.0\"",
            &format!("<rootfiles>{RF}</rootfiles><links>{foo}{foo}</links>"),
        );
        assert_eq!(ids("3.0", &x, &[("map.xhtml", MAP)]), ["OPF-003"]);
    }
}
