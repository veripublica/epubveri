//! Validation report: a flat list of diagnostics with epubcheck-style message IDs.

use std::fmt;

/// Severity of a diagnostic, in rank order, mirroring epubcheck's five-value
/// vocabulary — the same set the shared machine format reserves (FORMATS.md
/// §1.3, conventions v0.5). `Fatal` means processing of the input stopped;
/// `Usage` is an advisory that sits *below* `Info` — surfaced, never a failure.
/// Only `Error` and `Fatal` cross the valid/invalid line (see [`Report::is_valid`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Fatal,
    Error,
    Warning,
    Info,
    Usage,
}

impl Severity {
    /// The lowercase spelling the shared json envelope uses (FORMATS.md §1.3).
    /// The uppercase [`Display`](fmt::Display) form is for the human CLI report.
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Fatal => "fatal",
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Usage => "usage",
        }
    }
}

impl fmt::Display for Severity {
    // Uppercase, epubcheck-familiar, for the human CLI report. The json envelope
    // spells severity lowercase instead — use [`Severity::as_str`] there.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Fatal => "FATAL",
            Severity::Error => "ERROR",
            Severity::Warning => "WARNING",
            Severity::Info => "INFO",
            Severity::Usage => "USAGE",
        })
    }
}

/// A 1-indexed line/column position in a source file's original text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

impl Position {
    /// Position of `node` in its document's original text. DOM-based
    /// checks always have a `roxmltree::Node` in scope for the violation
    /// being reported, so this needs no extra plumbing.
    ///
    /// **`range().start`, deliberately: a finding points at where the fault
    /// begins, not at where a parser noticed it** (owner's decision,
    /// 2026-08-28, after JSWolf raised the difference on MobileRead #260).
    ///
    /// epubcheck reports the position its SAX cursor happened to be at when
    /// the fault surfaced, which gives three different anchors for three
    /// kinds of fault — measured, one book each:
    ///
    /// | fault | epubcheck's anchor |
    /// |---|---|
    /// | `element X not allowed` | just past the start tag |
    /// | `element X incomplete` | just past the **end** tag |
    /// | an attribute fault | just past the start tag's `>` |
    ///
    /// An empty `<guide>` opening at 11:9 and closing at 12:9 is therefore
    /// `12:17` there and `11:9` here. Both are internally consistent; only
    /// one of them is where the author has to go. Matching it would also mean
    /// handing epubsana a position it has to walk *backwards* from to find
    /// the element it repairs, and on nested elements it could not tell which
    /// opening tag the position belonged to.
    ///
    /// `node.range().end` reproduces epubcheck's number exactly if this is
    /// ever revisited — the divergence is a choice, not a limitation.
    ///
    /// The same principle settled #68, where stray text runs were collapsed
    /// onto their parent's single line:column and are now blamed at the run.
    pub(crate) fn of(node: roxmltree::Node) -> Position {
        // roxmltree counts rows and columns exactly as `of_offset` does (rows
        // by `\n`, columns in chars since it), so going through `of_offset`
        // changes no answer and lets a `LocationIndex` scope serve it.
        Self::of_offset(node.document().input_text(), node.range().start)
    }

    /// Position of `attr` itself - the first character of its name - rather
    /// than of the element carrying it.
    ///
    /// The distinction is the whole finding for an attribute fault: a reader
    /// (or a Sigil/calibre plugin placing a cursor) sent to the element start
    /// has to hunt along the start tag for the attribute we named, and on a
    /// long start tag that is the difference between a usable column and a
    /// decorative one. `element_path` has pinned the attribute since #18; this
    /// is the human half catching up.
    ///
    /// Not a parity change: epubcheck's SAX locator reports attribute faults at
    /// the character *after* the start tag's `>`, so its column pointed at
    /// neither the element nor the attribute and ours never matched it.
    pub(crate) fn of_attr(node: roxmltree::Node, attr: roxmltree::Attribute) -> Position {
        Self::of_offset(node.document().input_text(), attr.range().start)
    }

    /// Position of a byte `offset` into raw `text`. For checks that scan
    /// bytes/text directly instead of a parsed `roxmltree::Document`
    /// (e.g. `htm.rs`'s XML-declaration/DOCTYPE checks, which must still
    /// fire on documents that don't parse as well-formed XML).
    ///
    /// Column is counted in **chars**, not bytes, to match `Position::of`
    /// (which delegates to `roxmltree`'s own char-based column counting) -
    /// counting bytes instead would silently disagree with `of` on any line
    /// containing multi-byte UTF-8 text before the offset.
    ///
    /// Each call scans `text` up to `offset`, so a file with many findings
    /// pays for its length once per finding. A caller that reports many
    /// positions in one text opens a [`LocationIndex::scope`] over it first,
    /// and the calls inside answer from that instead.
    pub(crate) fn of_offset(text: &str, offset: usize) -> Position {
        if let Some(p) = LocationIndex::lookup(text, offset) {
            return p;
        }
        Self::scan(text, offset)
    }

    /// [`of_offset`](Self::of_offset) without the index: the definition the
    /// index has to agree with.
    fn scan(text: &str, offset: usize) -> Position {
        let before = &text[..offset.min(text.len())];
        let line = before.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
        let column = match before.rfind('\n') {
            Some(nl) => before[nl + 1..].chars().count() as u32 + 1,
            None => before.chars().count() as u32 + 1,
        };
        Position { line, column }
    }

    /// Position reported by a `roxmltree` parse error (its own row/column).
    /// For the "not well-formed XML" branches, which have a concrete parse
    /// error but no parsed node to point at - surfacing the exact spot the
    /// parser failed is far more actionable for a downstream fixer (e.g.
    /// epublift) than a bare file name.
    pub(crate) fn of_parse_error(err: &crate::ocf::XmlError) -> Position {
        let p = err.pos();
        Position {
            line: p.row,
            column: p.col,
        }
    }
}

/// Line starts for a text that many [`Position::of_offset`] calls are about,
/// so that each call costs a binary search instead of a scan from the top.
///
/// **Why it exists:** one stylesheet with 100,000 malformed selectors took
/// 23 s in 0.20.0, and twice the findings took four times as long, because
/// every position rescanned the file. A hostile book can do that on
/// purpose; a real one with a broken generator can do it by accident.
///
/// **Why a scope and not a cache keyed on the text:** a text is recognised
/// by its address and length, which is only an identity while the text is
/// alive and unchanged. The guard borrows it, so for exactly as long as the
/// index can be consulted, the text it was built from cannot be freed or
/// written, and no other string can turn up at that address.
///
/// Columns are counted forward from the previous answer when it was on the
/// same line and earlier, since findings mostly arrive in document order.
/// That is what keeps a minified stylesheet, all on one line, linear.
///
/// **Element paths have the same shape and share the scope.** The `p[3]` in
/// an element path counts same-named siblings before the element, and
/// counting them per finding made 50,000 schema findings among siblings take
/// 12 s. Inside a scope over a document's text, the first question about a
/// parent numbers all its element children in one pass.
pub(crate) struct LocationIndex {
    ptr: usize,
    len: usize,
    /// Byte offset of each line's first character, built on first use.
    line_starts: std::cell::OnceCell<Vec<usize>>,
    /// The last answer: byte offset, line, column.
    cursor: std::cell::Cell<(usize, u32, u32)>,
    /// Element node id to its 1-based index among same-named siblings, filled
    /// a parent at a time.
    element_indexes: std::cell::RefCell<std::collections::HashMap<usize, usize>>,
}

/// Removes the index it added from the thread's stack when dropped.
pub(crate) struct LocationScope<'t> {
    /// Whether this scope put an index on the stack, or found one there.
    own: bool,
    _text: std::marker::PhantomData<&'t str>,
}

thread_local! {
    static LOCATION_INDEXES: std::cell::RefCell<Vec<LocationIndex>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl LocationIndex {
    /// Answer `of_offset` calls about `text` from an index until the
    /// returned guard drops. Scopes nest; an inner one over a different text
    /// does not hide an outer one, and one over the same text uses the outer
    /// one's index: a document with many `<style>` elements opens a scope over
    /// itself for each, and building an index reads the whole text.
    pub(crate) fn scope(text: &str) -> LocationScope<'_> {
        let there = LOCATION_INDEXES.with(|s| {
            s.borrow()
                .iter()
                .any(|i| i.ptr == text.as_ptr() as usize && i.len == text.len())
        });
        if there {
            return LocationScope {
                own: false,
                _text: std::marker::PhantomData,
            };
        }
        let index = LocationIndex {
            ptr: text.as_ptr() as usize,
            len: text.len(),
            line_starts: std::cell::OnceCell::new(),
            cursor: std::cell::Cell::new((0, 1, 1)),
            element_indexes: std::cell::RefCell::new(std::collections::HashMap::new()),
        };
        LOCATION_INDEXES.with(|s| s.borrow_mut().push(index));
        LocationScope {
            own: true,
            _text: std::marker::PhantomData,
        }
    }

    fn lookup(text: &str, offset: usize) -> Option<Position> {
        LOCATION_INDEXES.with(|s| {
            s.borrow()
                .iter()
                .rev()
                .find(|i| i.ptr == text.as_ptr() as usize && i.len == text.len())
                .map(|i| i.position(text, offset))
        })
    }

    /// `el`'s 1-based index among its parent's element children with the
    /// same namespace and local name, from the scope over its document's
    /// text. `None` outside one, or for an element with no parent; the
    /// caller then counts for itself.
    pub(crate) fn element_index(el: roxmltree::Node) -> Option<usize> {
        let text = el.document().input_text();
        LOCATION_INDEXES.with(|s| {
            let s = s.borrow();
            let index = s
                .iter()
                .rev()
                .find(|i| i.ptr == text.as_ptr() as usize && i.len == text.len())?;
            let id = el.id().get_usize();
            if let Some(&n) = index.element_indexes.borrow().get(&id) {
                return Some(n);
            }
            let parent = el.parent()?;
            let mut seen: std::collections::HashMap<(Option<&str>, &str), usize> =
                std::collections::HashMap::new();
            let mut indexes = index.element_indexes.borrow_mut();
            for child in parent.children().filter(roxmltree::Node::is_element) {
                let name = child.tag_name();
                let n = seen.entry((name.namespace(), name.name())).or_insert(0);
                *n += 1;
                indexes.insert(child.id().get_usize(), *n);
            }
            indexes.get(&id).copied()
        })
    }

    fn position(&self, text: &str, offset: usize) -> Position {
        let offset = offset.min(text.len());
        let starts = self.line_starts.get_or_init(|| {
            std::iter::once(0)
                .chain(
                    text.bytes()
                        .enumerate()
                        .filter(|&(_, b)| b == b'\n')
                        .map(|(i, _)| i + 1),
                )
                .collect()
        });
        // The line holding `offset`: the last start at or before it.
        let line_ix = starts.partition_point(|&s| s <= offset) - 1;
        let line = line_ix as u32 + 1;
        let (prev_offset, prev_line, prev_column) = self.cursor.get();
        let column = if prev_line == line && prev_offset <= offset {
            prev_column + text[prev_offset..offset].chars().count() as u32
        } else {
            text[starts[line_ix]..offset].chars().count() as u32 + 1
        };
        self.cursor.set((offset, line, column));
        Position { line, column }
    }
}

impl Drop for LocationScope<'_> {
    fn drop(&mut self) {
        if self.own {
            LOCATION_INDEXES.with(|s| {
                s.borrow_mut().pop();
            });
        }
    }
}

/// What kind of thing a schema violation is, independent of how the message
/// happens to be worded.
///
/// **These six are not a classification invented for consumers — they are the
/// discriminant the RELAX NG engine already computes.** `rng::Blame` has exactly
/// these six states; `push_blame` reads them to pick the right anchor and
/// `Blame::describe` then renders them into an English sentence, at which point
/// the discriminant used to be dropped. epubsana was reconstructing it by
/// slicing the leading words of that sentence, which splits or merges its groups
/// silently whenever a message is improved — twice in the two weeks before this
/// shipped. So `violation_kind` restores a value we were deleting rather than
/// adding one we now have to maintain.
///
/// The mapping in [`crate::rng::Blame::kind`] **must stay a wildcard-free
/// `match`**. That is not style: it is the only thing that turns a seventh
/// engine state into a compile error here rather than a silent
/// reclassification, and a consumer's [`ALL`](ViolationKind::ALL) test is the
/// backstop for a property nothing but this note enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViolationKind {
    /// The element is not permitted at this position.
    ElementNotAllowed,
    /// A required child of the element is absent.
    IncompleteContent,
    /// The element is missing a required attribute.
    MissingAttribute,
    /// Character data where the content model admits none.
    StrayText,
    /// No attribute of this name is permitted at this position.
    AttributeNotAllowed,
    /// The attribute name is permitted; its value does not satisfy the datatype.
    InvalidAttributeValue,
}

impl ViolationKind {
    /// Every kind, so a consumer can assert the set it knows about and notice a
    /// seventh the moment it resolves a new version.
    ///
    /// This exists because the compile error people expect from an exhaustive
    /// enum does not actually fire for the two ways a consumer uses this:
    /// grouping needs `Ord`/`Hash`/`Eq`, and fixer dispatch is equality, and
    /// neither is a `match` (epubsana, 2026-08-22). Charging a major version for
    /// a signal a consumer has to build a deliberate tripwire to receive is a
    /// bad trade; `ALL` gives them the signal without it, and keeps giving it
    /// after this enum becomes `#[non_exhaustive]` at 1.0.
    pub const ALL: &'static [ViolationKind] = &[
        ViolationKind::ElementNotAllowed,
        ViolationKind::IncompleteContent,
        ViolationKind::MissingAttribute,
        ViolationKind::StrayText,
        ViolationKind::AttributeNotAllowed,
        ViolationKind::InvalidAttributeValue,
    ];

    /// The stable machine spelling, and what the json envelope carries. Fixed
    /// like a message ID: changing one is a breaking change for a consumer
    /// grouping on it, not a rewording.
    pub fn as_str(&self) -> &'static str {
        match self {
            ViolationKind::ElementNotAllowed => "element_not_allowed",
            ViolationKind::IncompleteContent => "incomplete_content",
            ViolationKind::MissingAttribute => "missing_attribute",
            ViolationKind::StrayText => "stray_text",
            ViolationKind::AttributeNotAllowed => "attribute_not_allowed",
            ViolationKind::InvalidAttributeValue => "invalid_attribute_value",
        }
    }
}

/// Which way a document fails to be well-formed XML, independent of how the
/// message is worded.
///
/// **Our own kinds, not the parser's.** roxmltree has thirty error variants,
/// some of which split one fault by the way its tokenizer meets it
/// (`InvalidChar` and `InvalidChar2`). Publishing those would tie a
/// consumer's dispatch to that parser. The mapping in
/// `crate::ocf::XmlError::kind` is a wildcard-free `match` over every variant,
/// so a variant a new roxmltree adds is a compile error there, not a silent
/// reclassification, the same guarantee [`ViolationKind`] gives. A
/// consumer's [`ALL`](XmlErrorKind::ALL) test is the backstop on its side.
///
/// Every kind is true in every case it is given. Where the fault has a
/// structural description only, the name says that and no more: an end tag
/// that closes an ancestor while a child is open is `EndTagMismatch` whether
/// the author mis-nested two elements or forgot to close one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum XmlErrorKind {
    /// An XML declaration (`<?xml `) anywhere but at the very start: after
    /// whitespace, or a second one inside the document. XML 1.0 production 22 puts
    /// `XMLDecl` first in the prolog.
    XmlDeclarationMisplaced,
    /// One start tag gives the same attribute twice, `xmlns` and `xmlns:a`
    /// included (XML 1.0 "Unique Att Spec"; Namespaces in XML 1.0 § 6.3).
    DuplicateAttribute,
    /// A prefix used on an element or attribute that no `xmlns:` declaration
    /// in scope binds.
    UnknownPrefix,
    /// An end tag whose name is not that of the element still open (XML 1.0
    /// "Element Type Match"). It names an open ancestor, except where an
    /// entity's markup keeps the open elements from being read off the text;
    /// then nothing is claimed about what it names.
    EndTagMismatch,
    /// An end tag that names no element open at that point, ancestors
    /// included: `<p>a</i></p>`, or the last tag of `<div/>a</div>`. A
    /// statement about the XML only: an HTML parser reads `<div/>` as a start
    /// tag, and that `</div>` as its end.
    EndTagUnmatched,
    /// In an XHTML document, an HTML void element (`hr`, `br`, `img`, …)
    /// written as a start tag with no end tag, met by its parent's end tag.
    /// XHTML requires `<br/>`: the one repair. Never given outside XHTML, where
    /// an element of the same name (`meta` in an OPF or NCX) has content.
    VoidElementUnclosed,
    /// A comment holding `--`, which XML 1.0 production 15 forbids (`--->` included).
    InvalidComment,
    /// An entity reference that is undeclared, malformed, recursive, or
    /// expands to an unbalanced tag; numeric character references included.
    EntityReference,
    /// A misuse of the reserved `xml` or `xmlns` prefixes or of their
    /// namespace names (Namespaces in XML 1.0 § 3).
    ReservedNamespace,
    /// The document ends before its root element, or a construct, is closed.
    UnexpectedEnd,
    /// The document has no root element.
    NoRoot,
    /// Any other violation of XML's grammar: a malformed name, a character
    /// XML does not allow, `<` in an attribute value, an unknown token, a
    /// malformed external identifier or CDATA section.
    Syntax,
    /// Not a well-formedness fault: the document exceeded a bound we set
    /// before parsing (nesting depth, entity expansion, element or attribute
    /// count) or one of the parser's limits, and was not read. A repairer must
    /// leave such a file alone.
    Refused,
}

impl XmlErrorKind {
    /// Every kind, so a consumer can assert the set it knows about; see
    /// [`ViolationKind::ALL`] for why this exists beside the enum.
    pub const ALL: &'static [XmlErrorKind] = &[
        XmlErrorKind::XmlDeclarationMisplaced,
        XmlErrorKind::DuplicateAttribute,
        XmlErrorKind::UnknownPrefix,
        XmlErrorKind::EndTagMismatch,
        XmlErrorKind::EndTagUnmatched,
        XmlErrorKind::VoidElementUnclosed,
        XmlErrorKind::InvalidComment,
        XmlErrorKind::EntityReference,
        XmlErrorKind::ReservedNamespace,
        XmlErrorKind::UnexpectedEnd,
        XmlErrorKind::NoRoot,
        XmlErrorKind::Syntax,
        XmlErrorKind::Refused,
    ];

    /// The stable machine spelling, and what the json envelope carries. Fixed
    /// like a message ID: changing one is a breaking change.
    pub fn as_str(&self) -> &'static str {
        match self {
            XmlErrorKind::XmlDeclarationMisplaced => "xml_declaration_misplaced",
            XmlErrorKind::DuplicateAttribute => "duplicate_attribute",
            XmlErrorKind::UnknownPrefix => "unknown_prefix",
            XmlErrorKind::EndTagMismatch => "end_tag_mismatch",
            XmlErrorKind::EndTagUnmatched => "end_tag_unmatched",
            XmlErrorKind::VoidElementUnclosed => "void_element_unclosed",
            XmlErrorKind::InvalidComment => "invalid_comment",
            XmlErrorKind::EntityReference => "entity_reference",
            XmlErrorKind::ReservedNamespace => "reserved_namespace",
            XmlErrorKind::UnexpectedEnd => "unexpected_end",
            XmlErrorKind::NoRoot => "no_root",
            XmlErrorKind::Syntax => "syntax",
            XmlErrorKind::Refused => "refused",
        }
    }
}

impl fmt::Display for XmlErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for ViolationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    /// epubcheck-compatible message ID (e.g. "RSC-001"). See `ids.rs`. The one
    /// exception is the tool-owned `ADV-*` advisory family (opt-in, `--advisory`),
    /// which epubcheck has no equivalent for.
    pub id: &'static str,
    pub severity: Severity,
    pub text: String,
    pub location: Option<String>,
    pub position: Option<Position>,
    /// epubveri's own stable, semantic sub-code (e.g.
    /// `"opf.spine.duplicate_itemref"`), distinguishing the many unrelated
    /// violations a shared, epubcheck-compatible `id` (esp. `RSC-005`) can
    /// mean. Every finding the library makes carries one. `id`
    /// itself never absorbs this: it stays exactly the epubcheck-
    /// compatibility contract it always was.
    pub rule: Option<&'static str>,
    /// The positional values interpolated into `text` (mirroring
    /// epubcheck's own Java message-template `{0}`/`{1}` approach) - lets
    /// a consumer eventually re-render `text` from a localized template
    /// keyed by `rule`, instead of parsing the English sentence. Empty
    /// when `rule` is `None` or the message has no interpolated values.
    pub params: Vec<String>,
    /// A machine-resolvable, XPath-style path to the offending node, with the
    /// namespace bindings needed to resolve it (issue #18). `Some` only at
    /// sites emitted through [`push_node`](Report::push_node) /
    /// [`push_node_attr`](Report::push_node_attr) — i.e. that had a
    /// `roxmltree` node in hand. Rollout is incremental, like `rule`/`params`.
    pub element_path: Option<crate::xmlext::NodePath>,
    /// Which of the six [`ViolationKind`]s a schema violation is, for a
    /// consumer that needs to group or dispatch on the *kind* of fault without
    /// parsing `text`.
    ///
    /// **`None` is a statement about the rule, never about the finding.** A rule
    /// that carries kinds always sets it — the mapping is a total `match` over
    /// the engine's six states, so there is no path that produces a kindless
    /// schema violation — and every other rule leaves it `None`. A consumer
    /// meeting `None` therefore knows it is looking at a rule outside this
    /// family, not at a violation whose kind we failed to determine
    /// (epubsana's requirement, 2026-08-22).
    ///
    /// ## What `params[0]` means when this is `Some`
    ///
    /// `params[0]` is the name of the finding's subject, and **the spelling
    /// differs by kind**, deliberately:
    ///
    /// - [`AttributeNotAllowed`](ViolationKind::AttributeNotAllowed) and
    ///   [`InvalidAttributeValue`](ViolationKind::InvalidAttributeValue): the
    ///   attribute name *as qualified for display*, carrying the conventional
    ///   prefix for the `epub`, `xml`, `xlink` and `opf` namespaces and bare
    ///   otherwise.
    /// - The element kinds and [`StrayText`](ViolationKind::StrayText): the
    ///   **local name** of the element (for stray text, of its containing
    ///   element), never prefixed.
    ///
    /// The two spellings never meet inside one group key, because the kind
    /// already separates attribute faults from element faults — which is why
    /// this is left as it is rather than made uniform. Changing either spelling
    /// is a release-note event.
    ///
    /// **`params[0]` is not a string that appears in the document.** The
    /// attribute prefix is reconstructed from the namespace rather than read
    /// from the source (see `rng::qualified_attribute_name`), so a book binding
    /// `xmlns:e="http://www.idpf.org/2007/ops"` and writing `e:type` still
    /// yields `"epub:type"`. It is an identity token for display and grouping,
    /// and **must not be used as a lookup key into the source text**.
    ///
    /// ## What the rest of `params` carries
    ///
    /// `params[1..]` is detail, and its meaning follows the kind. For
    /// [`MissingAttribute`](ViolationKind::MissingAttribute) it is the
    /// **local names of the attributes the element still needs**, sorted and
    /// de-duplicated — so an `<img>` with no `alt` arrives as
    /// `["img", "alt"]`. It can be empty when the pattern demands an
    /// attribute it cannot name (a wildcard name class), which is the same
    /// condition that leaves the message generic. Added after JSWolf's
    /// MobileRead #256, alongside naming them in the text; the two element
    /// kinds already carried their detail the same way, and this kind was
    /// the odd one out because it did not compute the names at all.
    ///
    /// One known limit, inherited rather than introduced: element names are
    /// local, so `(violation_kind, params[0])` cannot distinguish two
    /// namespaces — an SVG `title` and an XHTML `title` share a key, as do a
    /// no-namespace `html` and a real one. The message can say so (#84); the
    /// key cannot represent it.
    pub violation_kind: Option<ViolationKind>,
    /// Which [`XmlErrorKind`] a document that is not well-formed XML has, for
    /// a consumer that repairs or groups these without parsing `text`
    /// (epubsana, 2026-12-09).
    ///
    /// **`None` is a statement about the rule, never about the finding**, as
    /// with [`violation_kind`](Message::violation_kind). Every finding of a
    /// `*.malformed_xml` rule sets it, since the mapping from the parser's
    /// errors is a total `match`, and no other rule does.
    ///
    /// ## What `params` carries when this is `Some`
    ///
    /// Only names, as the document spells them, and only for these kinds:
    ///
    /// - [`DuplicateAttribute`](XmlErrorKind::DuplicateAttribute): `[name]`,
    ///   the repeated attribute's qualified name as written (`xml:lang`,
    ///   `xmlns:a`, `xmlns`). **`position` points at the second occurrence**,
    ///   the one the parser refused; the first stands earlier in the same tag.
    /// - [`UnknownPrefix`](XmlErrorKind::UnknownPrefix): `[prefix]`.
    /// - [`EndTagMismatch`](XmlErrorKind::EndTagMismatch) and
    ///   [`EndTagUnmatched`](XmlErrorKind::EndTagUnmatched): `[expected, found]`,
    ///   the qualified name of the element still open and of the end tag that
    ///   arrived instead. `position` points at that end tag.
    /// - [`VoidElementUnclosed`](XmlErrorKind::VoidElementUnclosed): `[name]`,
    ///   the void element's qualified name.
    /// - [`EntityReference`](XmlErrorKind::EntityReference): `[name]` for a
    ///   reference to an undeclared entity, nothing for the other entity
    ///   faults.
    ///
    /// Every other kind carries no params. Until 0.57.0 the `ocf.*` rules
    /// carried the English detail in `params` instead; it is in `text` alone
    /// now.
    pub xml_error: Option<XmlErrorKind>,
}

impl Message {
    /// One finding, in the exact line format the `epubveri` CLI prints. No
    /// trailing newline.
    ///
    /// ```text
    /// ERROR RSC-020: NCX content src 'a b.xhtml' contains unencoded spaces [toc.ncx:18:7]
    /// ```
    ///
    /// **This is the primitive on purpose, and [`Report::render_human`] is
    /// built on it rather than the other way round.** epubsana asked for it
    /// that way (2026-08-21) and the reasoning generalises to any consumer:
    /// its own output groups findings by rule, and by message shape inside
    /// `schema_violation`, because a flat 3,113-line dump is the experience it
    /// exists to improve. A whole-report call cannot serve that — a consumer
    /// that only has one would reimplement this line and drift from it the
    /// first time either side touches a severity word, the location brackets
    /// or the spacing, silently and with nothing failing.
    ///
    /// So: group however you like, and never diverge on the line itself.
    pub fn render_human(&self) -> String {
        let loc = self
            .location
            .as_deref()
            .map(|l| match self.position {
                Some(p) => format!(" [{l}:{}:{}]", p.line, p.column),
                None => format!(" [{l}]"),
            })
            .unwrap_or_default();
        format!("{} {}: {}{}", self.severity, self.id, self.text, loc)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub messages: Vec<Message>,
    /// The `version` the package document declared (`"3.0"`, `"2.0"`, …), as
    /// written — `None` when no OPF was reached or it declared no version.
    ///
    /// Recorded because some checks are version-dependent but run outside the
    /// package document entirely: PKG-017 vs PKG-024 pick their ID and
    /// severity by EPUB version, yet the filename they judge is only known to
    /// the file-level entry point, which never sees the OPF. Consumers get it
    /// for free — epubcheck likewise reports which version it validated.
    ///
    /// A multi-rendition publication has one per rootfile; this holds the
    /// last one checked. They must agree for the book to be valid anyway
    /// (a mixed set is PKG-013).
    pub epub_version: Option<String>,
}

impl Report {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, id: &'static str, severity: Severity, text: impl Into<String>) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: None,
            position: None,
            rule: None,
            params: Vec::new(),
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    pub fn push_at(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: None,
            rule: None,
            params: Vec::new(),
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push_at`, but also records the exact source position of the
    /// violation (see `Position::of`/`Position::of_offset`).
    pub fn push_at_pos(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        position: Position,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(position),
            rule: None,
            params: Vec::new(),
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push`, but also records a stable semantic sub-code (`rule`)
    /// and the values interpolated into `text` (`params`) - for sites
    /// retrofitted for issue #2's `rule`/`params` rollout where there's
    /// no `location` at all (e.g. a whole-container failure detected
    /// before any file/OPF is even identified).
    pub fn push_rule(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: None,
            position: None,
            rule: Some(rule),
            params,
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push_at`, but also records a stable semantic sub-code
    /// (`rule`) and the values interpolated into `text` (`params`) - for
    /// sites retrofitted for issue #2's `rule`/`params` rollout where no
    /// node (and so no `Position`) is available. See `push_full` for the
    /// position-carrying equivalent.
    pub fn push_at_rule(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: None,
            rule: Some(rule),
            params,
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push_at_pos`, but also records a stable semantic sub-code
    /// (`rule`) and the values interpolated into `text` (`params`) - see
    /// `Message::rule`/`Message::params`. The most complete variant;
    /// used only at call sites retrofitted for issue #2's incremental
    /// `rule`/`params` rollout (`RSC-005` first).
    #[allow(clippy::too_many_arguments)]
    pub fn push_full(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        position: Position,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(position),
            rule: Some(rule),
            params,
            element_path: None,
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push_full`, but with a **pre-computed** `position` and
    /// `element_path` (issue #22). For findings emitted after the document that
    /// held the offending node has already gone out of scope - the source
    /// location is captured earlier (while the node is live) and carried here.
    /// e.g. RSC-011 anchors at the source `<a>` hyperlink, collected in an
    /// earlier per-document pass.
    #[allow(clippy::too_many_arguments)]
    pub fn push_full_path(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        position: Position,
        element_path: crate::xmlext::NodePath,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(position),
            rule: Some(rule),
            params,
            element_path: Some(element_path),
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like `push_full`, but derives both the source `position` and a
    /// machine-resolvable `element_path` (issue #18) from the `roxmltree`
    /// node the finding is anchored at, instead of a pre-computed `Position`.
    /// For node-anchored sites whose finding is about a whole element.
    #[allow(clippy::too_many_arguments)]
    pub fn push_node(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        node: roxmltree::Node,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(Position::of(node)),
            rule: Some(rule),
            params,
            element_path: Some(crate::xmlext::node_path(node)),
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Like [`Report::push_node`], but the finding is about a run of text;
    /// the element path pins the text run (`…/text()[n]`) rather than
    /// resolving to its containing element.
    #[allow(clippy::too_many_arguments)]
    pub fn push_node_text(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        node: roxmltree::Node,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.push_full_path(
            id,
            severity,
            text,
            location,
            Position::of(node),
            crate::xmlext::node_path_text(node),
            rule,
            params,
        );
    }

    /// Like `push_node`, but the finding is about a specific `attr` of `node`:
    /// the `element_path` ends in an `/@name` step pinning that attribute
    /// (issue #18) and the `position` points at the attribute itself — its
    /// first character, not the `<` of the element carrying it.
    #[allow(clippy::too_many_arguments)]
    pub fn push_node_attr(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        node: roxmltree::Node,
        attr: roxmltree::Attribute,
        rule: &'static str,
        params: Vec<String>,
    ) {
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(Position::of_attr(node, attr)),
            rule: Some(rule),
            params,
            element_path: Some(crate::xmlext::node_path_attr(node, attr)),
            violation_kind: None,
            xml_error: None,
        });
    }

    /// Attach a [`ViolationKind`] to the message that was **just pushed**.
    ///
    /// Deliberately not a parameter on the three `push_node*` helpers: they have
    /// well over a hundred call sites between them and all but the schema
    /// violations would pass `None`, which is a lot of noise to carry a value
    /// exactly one caller can supply. `push_blame` is that caller, it already
    /// owns the three-way routing, and it calls this on the line after the push
    /// — so the pairing is local enough to read in one glance and has nowhere
    /// to drift to.
    ///
    /// A no-op on an empty report rather than a panic: the only way to reach
    /// that is a caller that pushed nothing, and taking down an embedder over a
    /// missing diagnostic annotation is the wrong trade.
    pub(crate) fn attach_violation_kind(&mut self, kind: ViolationKind) {
        if let Some(m) = self.messages.last_mut() {
            m.violation_kind = Some(kind);
        }
    }

    /// Push the finding for a document that is not well-formed XML: the one
    /// way every `*.malformed_xml` rule reports, so each carries its
    /// [`XmlErrorKind`] and the names [`Message::xml_error`] documents, and
    /// none can forget them.
    ///
    /// `source` is the text that was parsed, which the names are read from.
    /// `xhtml` says whether it is an XHTML document, the one place
    /// [`XmlErrorKind::VoidElementUnclosed`] can be true.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_malformed_xml(
        &mut self,
        id: &'static str,
        severity: Severity,
        text: impl Into<String>,
        location: impl Into<String>,
        err: &crate::ocf::XmlError,
        source: &str,
        xhtml: bool,
        rule: &'static str,
    ) {
        let (kind, params) = err.kind(source, xhtml);
        self.messages.push(Message {
            id,
            severity,
            text: text.into(),
            location: Some(location.into()),
            position: Some(Position::of_parse_error(err)),
            rule: Some(rule),
            params,
            element_path: None,
            violation_kind: None,
            xml_error: Some(kind),
        });
    }

    fn count(&self, sev: Severity) -> usize {
        self.messages.iter().filter(|m| m.severity == sev).count()
    }

    pub fn errors(&self) -> usize {
        self.count(Severity::Error)
    }

    /// Count of `Fatal`-severity findings — a defect that stopped processing.
    /// Kept separate from [`errors`](Self::errors): a consumer reading
    /// `{errors: N}` sees the same number it always did, and asks for fatals by
    /// name. Both count toward [`is_valid`](Self::is_valid).
    pub fn fatals(&self) -> usize {
        self.count(Severity::Fatal)
    }

    pub fn warnings(&self) -> usize {
        self.count(Severity::Warning)
    }

    /// Count of `Info`-severity findings — neutral facts about the book.
    pub fn infos(&self) -> usize {
        self.count(Severity::Info)
    }

    /// Count of `Usage`-severity findings — features the book *uses*, with
    /// nothing wrong. Includes the `ADV-*`/`NEXT-*` families, which are emitted
    /// at this severity.
    pub fn usages(&self) -> usize {
        self.count(Severity::Usage)
    }

    /// Valid = no `error`- or `fatal`-severity findings (conventions v0.5 §6's
    /// verifier threshold). Warnings, info and usage findings are reported but
    /// never make a book invalid.
    pub fn is_valid(&self) -> bool {
        self.errors() == 0 && self.fatals() == 0
    }

    /// The verdict line the CLI closes a report with. No trailing newline.
    ///
    /// ```text
    /// — 0 error(s), 1 warning(s): VALID
    /// ```
    ///
    /// The fatal count leads only when there is one, so a fatal-only book does
    /// not read as "0 error(s) … INVALID".
    ///
    /// Separate from [`render_human`](Self::render_human) because a consumer
    /// that prints our findings under its own verdict wants the lines without
    /// this, and one that mirrors the CLI wants both.
    pub fn render_summary(&self) -> String {
        let fatals = self.fatals();
        let head = if fatals > 0 {
            format!("{fatals} fatal, ")
        } else {
            String::new()
        };
        format!(
            "— {}{} error(s), {} warning(s): {}",
            head,
            self.errors(),
            self.warnings(),
            if self.is_valid() { "VALID" } else { "INVALID" }
        )
    }

    /// Every finding, one per line, then the verdict — the body of what the
    /// CLI prints for a single book. No trailing newline.
    ///
    /// Built on [`Message::render_human`], which is the primitive; see its
    /// note for why that direction matters to consumers that group findings
    /// rather than listing them flat.
    pub fn render_human(&self) -> String {
        let mut out = String::new();
        for m in &self.messages {
            out.push_str(&m.render_human());
            out.push('\n');
        }
        out.push_str(&self.render_summary());
        out
    }

    /// Order findings the way epubcheck does — by document position — so a book
    /// reads top-to-bottom instead of in check-execution order. Checks run in
    /// passes (grammar, then Schematron, then hand-coded, then CSS, …) and each
    /// walks the document its own way, so without this the same error scattered
    /// down a file comes out interleaved by *which check* found it, not *where*
    /// — and any check that iterates a hash container adds a nondeterministic
    /// shuffle on top (MobileRead #111 / issue #32).
    ///
    /// Files keep their existing first-seen order — the spine/processing order
    /// the validator already emits them in — so only the ordering *within* each
    /// file changes, sorted by `(line, column)`. The sort is stable, so findings
    /// at the same spot (and file-level findings with no position, which sort to
    /// the front of their file) keep their original relative order. Called once
    /// at the end of validation, so every consumer (CLI, wasm, JSON) sees it.
    pub fn sort_by_document_order(&mut self) {
        let mut file_order: std::collections::HashMap<Option<String>, usize> =
            std::collections::HashMap::new();
        for m in &self.messages {
            if !file_order.contains_key(&m.location) {
                file_order.insert(m.location.clone(), file_order.len());
            }
        }
        self.messages.sort_by_key(|m| {
            (
                file_order[&m.location],
                m.position.map(|p| (p.line, p.column)),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::ViolationKind as K;

    /// The six machine spellings are a contract: a consumer groups on them and
    /// the json envelope carries them, so changing one is a breaking change
    /// rather than a rewording. Spelled out here so that editing `as_str` has
    /// to be deliberate.
    #[test]
    fn the_kind_spellings_are_fixed() {
        assert_eq!(K::ElementNotAllowed.as_str(), "element_not_allowed");
        assert_eq!(K::IncompleteContent.as_str(), "incomplete_content");
        assert_eq!(K::MissingAttribute.as_str(), "missing_attribute");
        assert_eq!(K::StrayText.as_str(), "stray_text");
        assert_eq!(K::AttributeNotAllowed.as_str(), "attribute_not_allowed");
        assert_eq!(K::InvalidAttributeValue.as_str(), "invalid_attribute_value");
        assert_eq!(K::StrayText.to_string(), "stray_text");
    }

    /// `ALL` really lists every kind, once.
    ///
    /// **Be honest about what this can and cannot catch.** A `const` array is
    /// perfectly happy to be short, so no compiler and no test can prove `ALL`
    /// is complete from `ALL` alone — the list below is hand-written and shares
    /// the omission it is checking for. What makes the pair work is that adding
    /// a seventh variant is a **compile error** in `as_str` and in
    /// `Blame::kind`, and the `match` below is a third site that fails the same
    /// way; whoever fixes those three arms is standing next to `ALL` each time.
    /// The real backstop is a consumer's own `ALL` test, which is the reason
    /// this const exists (epubsana, 2026-08-22).
    #[test]
    fn all_lists_every_kind_exactly_once() {
        let witnesses = [
            K::ElementNotAllowed,
            K::IncompleteContent,
            K::MissingAttribute,
            K::StrayText,
            K::AttributeNotAllowed,
            K::InvalidAttributeValue,
        ];
        for w in witnesses {
            // Wildcard-free: a seventh variant stops this compiling.
            match w {
                K::ElementNotAllowed
                | K::IncompleteContent
                | K::MissingAttribute
                | K::StrayText
                | K::AttributeNotAllowed
                | K::InvalidAttributeValue => {}
            }
            assert!(K::ALL.contains(&w), "{w} is missing from ALL");
        }
        assert_eq!(K::ALL.len(), witnesses.len(), "ALL has an extra entry");

        let mut spellings: Vec<_> = K::ALL.iter().map(|k| k.as_str()).collect();
        spellings.sort_unstable();
        spellings.dedup();
        assert_eq!(spellings.len(), K::ALL.len(), "two kinds share a spelling");
    }

    use super::*;

    // The migration trap (conventions v0.5 §6, unfold note): the valid/invalid
    // line is error-AND-above. A warning-only book is valid; the moment a fatal
    // appears the book is invalid — and a fatal is never miscounted as an error.
    #[test]
    fn fatal_and_error_invalidate_a_book_but_a_warning_does_not() {
        let mut r = Report::new();
        // Real constants, not literals: `"HTM-060"` stood here, a spelling
        // epubcheck never emits (it has only `HTM_060a`/`b`).
        r.push(crate::ids::HTM_060A, Severity::Warning, "a warning");
        r.push(crate::ids::OPF_090, Severity::Usage, "an advisory");
        r.push(crate::ids::HTM_055, Severity::Info, "a note");
        assert!(
            r.is_valid(),
            "warning/info/usage alone must stay valid (exit 0)"
        );

        r.push("PKG-006", Severity::Fatal, "the container stopped us");
        assert!(!r.is_valid(), "a fatal must make the book invalid (exit 1)");
        assert_eq!(r.errors(), 0, "a fatal is not counted as an error");
        assert_eq!(r.fatals(), 1);
        assert_eq!(r.warnings(), 1);
    }

    #[test]
    fn of_offset_first_line_first_column() {
        assert_eq!(
            Position::of_offset("<a/>", 0),
            Position { line: 1, column: 1 }
        );
    }

    #[test]
    fn of_offset_advances_line_and_resets_column_after_newline() {
        let text = "line one\nline two\nline three";
        // Offset of the 'l' starting "line three".
        let offset = text.find("line three").unwrap();
        assert_eq!(
            Position::of_offset(text, offset),
            Position { line: 3, column: 1 }
        );
    }

    #[test]
    fn of_offset_counts_chars_not_bytes_for_multibyte_utf8() {
        // "café" has 4 chars but 5 bytes (é is 2 bytes) - the offset right
        // after it must report column 5 (char count), not 6 (byte count),
        // to stay consistent with `Position::of`'s roxmltree-backed,
        // char-based column counting.
        let text = "café<br/>";
        let offset = text.find("<br/>").unwrap();
        assert_eq!(
            Position::of_offset(text, offset),
            Position { line: 1, column: 5 }
        );
    }

    /// Inside a scope the index answers, and its answer is the scan's at
    /// every offset, in any order: forwards, backwards, repeated, across
    /// lines, on a long single line, with multi-byte text and CRLF.
    #[test]
    fn the_position_index_agrees_with_the_scan_everywhere() {
        let texts = [
            String::new(),
            "a\nbc\n\ndéf\r\ngh".to_string(),
            "çğış".repeat(500),
            "x\n".repeat(300) + &"é".repeat(300),
        ];
        for text in &texts {
            let boundaries: Vec<usize> = (0..=text.len())
                .filter(|&i| text.is_char_boundary(i))
                .collect();
            // Forwards, then backwards, then strided, so the cursor is both
            // used and refused.
            let mut order = boundaries.clone();
            order.extend(boundaries.iter().rev());
            order.extend(boundaries.iter().step_by(7));
            order.push(text.len() + 10); // past the end clamps, as the scan does
            let _scope = LocationIndex::scope(text);
            for &offset in &order {
                assert_eq!(
                    Position::of_offset(text, offset),
                    Position::scan(text, offset),
                    "offset {offset} of {text:?}"
                );
            }
        }
    }

    /// A scope covers only its own text, nested scopes do not hide each
    /// other, and dropping one leaves the scan in charge again.
    #[test]
    fn a_position_scope_covers_its_text_only() {
        let outer = "a\nb\nc".to_string();
        let inner = "x\ny".to_string();
        let lookup = |t: &str| LocationIndex::lookup(t, 2);
        assert_eq!(lookup(&outer), None);
        {
            let _o = LocationIndex::scope(&outer);
            assert!(lookup(&outer).is_some());
            assert_eq!(lookup(&inner), None);
            {
                let _i = LocationIndex::scope(&inner);
                assert!(lookup(&outer).is_some());
                assert_eq!(lookup(&inner), Some(Position { line: 2, column: 1 }));
            }
            assert_eq!(lookup(&inner), None);
            // A slice of the text is a different text to the index.
            assert_eq!(lookup(&outer[..3]), None);
        }
        assert_eq!(lookup(&outer), None);
    }

    #[test]
    fn of_matches_of_offset_for_the_same_node_position() {
        // A node preceded by multi-byte UTF-8 text on an earlier line -
        // `Position::of` (via roxmltree) and `Position::of_offset` (the
        // hand-rolled equivalent used for raw byte/text scans) must agree,
        // since both are surfaced through the same `Message.position`
        // field and consumers shouldn't see the counting convention change
        // depending on which check produced a given finding.
        let xml = "<root><a>café</a>\n<child/></root>";
        let doc = crate::ocf::parse_xml(xml).unwrap();
        let child = doc
            .descendants()
            .find(|n| n.tag_name().name() == "child")
            .unwrap();
        let via_node = Position::of(child);
        let offset = xml.rfind("<child/>").unwrap();
        let via_offset = Position::of_offset(xml, offset);
        assert_eq!(via_node, via_offset);
    }

    #[test]
    fn sort_orders_within_file_by_position_keeping_first_seen_file_order() {
        let mut r = Report::new();
        let pos = |line, column| Position { line, column };
        // File B is seen first, its findings pushed out of position order (as
        // separate check passes would); then a B file-level finding with no
        // position; then file A. Only within-file order should change.
        r.push_at_pos("RSC-005", Severity::Error, "b:20", "B.xhtml", pos(20, 1));
        r.push_at_pos("RSC-005", Severity::Error, "b:5:9", "B.xhtml", pos(5, 9));
        r.push_at_pos("RSC-005", Severity::Error, "b:5:2", "B.xhtml", pos(5, 2));
        r.push_at("RSC-005", Severity::Error, "b:file-level", "B.xhtml");
        r.push_at_pos("RSC-005", Severity::Error, "a:3", "A.xhtml", pos(3, 1));

        r.sort_by_document_order();

        let order: Vec<&str> = r.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            order,
            vec![
                "b:file-level", // no position sorts to the front of its file
                "b:5:2",        // (5,2) before (5,9) before (20,1)
                "b:5:9",
                "b:20",
                "a:3", // file A stays after B (first-seen file order preserved)
            ]
        );
    }

    #[test]
    fn sort_is_stable_for_findings_at_the_same_position() {
        let mut r = Report::new();
        let pos = Position { line: 9, column: 1 };
        // Two findings at the exact same spot (e.g. two bad attributes on one
        // element) must keep the order they were pushed in.
        r.push_at_pos("RSC-005", Severity::Error, "first", "c.xhtml", pos);
        r.push_at_pos("RSC-005", Severity::Error, "second", "c.xhtml", pos);
        r.sort_by_document_order();
        let order: Vec<&str> = r.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(order, vec!["first", "second"]);
    }
}
