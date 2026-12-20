//! epubcheck-compatible message IDs.
//!
//! Reconciled 2026-06-27 against epubcheck's own `MessageBundle.properties` and
//! `.feature` corpus, so the IDs we emit match what epubcheck actually reports
//! (drop-in familiarity). Key lesson from the reconciliation: epubcheck enforces
//! most package-document constraints via RelaxNG + Schematron and surfaces them
//! all under the single catch-all **RSC-005** ("Error while parsing file"). So
//! conditions that *feel* like they deserve a dedicated OPF code (missing
//! dc:title/identifier/language, a missing nav doc, a malformed/duplicate
//! manifest item) are reported by epubcheck as RSC-005 — and we match that.
//!
//! Only a handful of our structural checks have dedicated codes; those are used
//! verbatim below. Our message *wording* is our own (we do not copy epubcheck's).
//!
//! **One deliberate exception — the `ADV-*` advisory family.** Every other ID
//! here is one epubcheck also emits; `ADV-*` is epubveri's own, for opt-in
//! *advisory* checks epubcheck has no verdict on (enabled only by `--advisory`,
//! always `Usage` severity, never affecting the exit code). It is given a
//! distinct family precisely so it can never be mistaken for an epubcheck code:
//! matching epubcheck on verdicts means not inventing a `CSS-0xx` it doesn't
//! define. See the [`crate::css`] unknown-property/descriptor checks.

// --- Packaging / OCF ---
pub const PKG_001: &str = "PKG-001"; // a requested EPUB version disagrees with the declared one
pub const PKG_003: &str = "PKG-003"; // the zip file is empty
pub const PKG_004: &str = "PKG-004"; // corrupted/unreadable ZIP header (not a usable OCF)
pub const PKG_005: &str = "PKG-005"; // the mimetype entry's ZIP header has a non-empty extra field
pub const PKG_006: &str = "PKG-006"; // mimetype entry missing or not first in the archive
pub const PKG_007: &str = "PKG-007"; // mimetype contents != application/epub+zip, or the entry is compressed (EPUB 3.3 §4.3.3)
pub const PKG_008: &str = "PKG-008"; // the ZIP archive could not be opened at all
pub const PKG_009: &str = "PKG-009"; // a file name contains a forbidden character
pub const PKG_010: &str = "PKG-010"; // an href contains unencoded spaces
pub const PKG_011: &str = "PKG-011"; // a file name ends with a full stop
pub const PKG_012: &str = "PKG-012"; // a file name contains non-ASCII characters (usage)
pub const PKG_013: &str = "PKG-013"; // container.xml declares more than one OPF rootfile (EPUB2)
pub const PKG_014: &str = "PKG-014"; // an empty directory is present in the OCF container
pub const PKG_016: &str = "PKG-016"; // the file's own ".epub" extension is not lowercase
pub const PKG_017: &str = "PKG-017"; // uncommon file extension on an EPUB 2 book (warning)
pub const PKG_018: &str = "PKG-018"; // the input file does not exist (CLI-level)
pub const PKG_021: &str = "PKG-021"; // an image resource is corrupt (its bytes don't match any known image format)
pub const PKG_022: &str = "PKG-022"; // an image resource's file extension is missing or doesn't match its actual format
pub const PKG_023: &str = "PKG-023"; // a validation profile was requested for an EPUB 2 book (usage)
pub const PKG_024: &str = "PKG-024"; // uncommon file extension on an EPUB 3 book (usage)
pub const PKG_025: &str = "PKG-025"; // a publication resource is stored inside META-INF
pub const PKG_026: &str = "PKG-026"; // font-obfuscated resource isn't a font Core Media Type
pub const PKG_027: &str = "PKG-027"; // Java's ZipFile refuses the central directory ("invalid CEN header")

// --- Resources / generic ---
pub const RSC_001: &str = "RSC-001"; // a referenced file could not be found
pub const RSC_002: &str = "RSC-002"; // META-INF/container.xml is missing
pub const RSC_003: &str = "RSC-003"; // no rootfile with the OPF media type in container.xml
pub const RSC_004: &str = "RSC-004"; // a resource is encrypted; its content is not checked (INFO)
// RSC-005 is epubcheck's RelaxNG/Schematron catch-all. We emit it for: XML not
// well-formed; missing required metadata (dc:title / dc:language / dc:identifier);
// a malformed manifest <item> (missing id/href/media-type); a duplicate manifest
// id; and a missing EPUB 3 navigation document.
pub const RSC_005: &str = "RSC-005";
pub const RSC_006: &str = "RSC-006"; // a remote resource is referenced from an HTML "a" element
// Same defect, usage-level: an unreferenced remote manifest item in a book
// that has scripts, which could fetch it at runtime.
pub const RSC_006B: &str = "RSC-006b";
pub const RSC_007: &str = "RSC-007"; // a reference points to a resource missing from the publication
// The warning form, and the only case epubcheck splits out: an EPUB 3 package
// `<link href>` whose target is not in the container.
pub const RSC_007W: &str = "RSC-007w";
pub const RSC_008: &str = "RSC-008"; // a remote resource is used but not declared in the manifest
pub const RSC_009: &str = "RSC-009"; // a non-SVG image is referenced with a URL fragment identifier
pub const RSC_010: &str = "RSC-010"; // a toc nav link targets a resource that isn't a Content Document
pub const RSC_011: &str = "RSC-011"; // a hyperlinked document isn't listed in the spine
pub const RSC_012: &str = "RSC-012"; // a content src/href fragment identifier doesn't resolve
pub const RSC_013: &str = "RSC-013"; // a stylesheet reference has a URL fragment identifier
pub const RSC_014: &str = "RSC-014"; // a hyperlink targets an incompatible resource type (e.g. an SVG symbol)
pub const RSC_015: &str = "RSC-015"; // an SVG "use" element's href has no fragment identifier
pub const RSC_016: &str = "RSC-016"; // a malformed or unknown XML entity reference
pub const RSC_017: &str = "RSC-017"; // a deprecated construct is used (e.g. epub:switch)
pub const RSC_019: &str = "RSC-019"; // a multi-rendition publication has no META-INF/metadata.xml
pub const RSC_020: &str = "RSC-020"; // a URL is not conforming (spaces, unparseable host, missing slashes)
pub const RSC_025: &str = "RSC-025"; // SVG content-model violation (usage)
pub const RSC_029: &str = "RSC-029"; // a data URL is used where it isn't allowed
pub const RSC_027: &str = "RSC-027"; // the OPF/content document is UTF-16 encoded (warning)
pub const RSC_028: &str = "RSC-028"; // the OPF/content document uses a disallowed non-UTF-8 encoding
pub const RSC_030: &str = "RSC-030"; // a file: URL is used, which is not allowed
pub const RSC_031: &str = "RSC-031"; // a remote resource uses http instead of https
pub const RSC_032: &str = "RSC-032"; // a foreign resource is used with no required fallback
pub const RSC_033: &str = "RSC-033"; // a local reference has a URL query string
pub const RSC_034: &str = "RSC-034"; // a script resource's media type is not JavaScript (epubcheck 5.4.0)
pub const RSC_035: &str = "RSC-035"; // a legacy JavaScript media type (usage, epubcheck 5.4.0)
pub const RSC_036: &str = "RSC-036"; // an obsolete but conforming HTML feature (usage, epubcheck 5.4.0)
pub const OBS_001: &str = "OBS-001"; // a feature EPUB 3.4 marks as outdated (usage, epubcheck 5.4.0)
pub const RSC_026: &str = "RSC-026"; // a URL is path-absolute or escapes the container root

// --- OPF package document (dedicated codes, used verbatim) ---
pub const OPF_005: &str = "OPF-005"; // a prefix declaration has no URI after the prefix name
pub const OPF_006: &str = "OPF-006"; // a prefix declaration's URI is not a valid URI
// epubcheck's `VocabUtil.checkPrefixes` is one if/else-if chain per mapping,
// so exactly one of these four can fire for a given prefix. The bare OPF-007
// is the chain's `else`.
pub const OPF_007: &str = "OPF-007"; // a reserved vocabulary prefix is redeclared
pub const OPF_007A: &str = "OPF-007a"; // the reserved "_" prefix is declared
pub const OPF_007B: &str = "OPF-007b"; // a prefix is mapped to a default-vocabulary URI
pub const OPF_007C: &str = "OPF-007c"; // a prefix is mapped to the Dublin Core elements namespace
pub const OPF_001: &str = "OPF-001"; // error parsing the EPUB version
pub const OPF_002: &str = "OPF-002"; // the OPF file was not found in the EPUB
pub const OPF_029: &str = "OPF-029"; // a resource's declared media-type doesn't match its actual (sniffed) format
pub const OPF_030: &str = "OPF-030"; // the unique-identifier was not found
pub const OPF_033: &str = "OPF-033"; // the spine contains no linear resources
pub const OPF_034: &str = "OPF-034"; // the spine references the same manifest item more than once
pub const OPF_043: &str = "OPF-043"; // spine item w/ non-content media-type has no fallback
pub const OPF_044: &str = "OPF-044"; // spine item w/ non-content media-type: fallback chain never reaches a content doc
pub const OPF_049: &str = "OPF-049"; // spine itemref idref not found in the manifest
pub const OPF_050: &str = "OPF-050"; // spine 'toc' references a non-NCX resource
pub const OPF_012: &str = "OPF-012"; // Data Navigation Document isn't application/xhtml+xml
pub const OPF_013: &str = "OPF-013"; // a declared type attribute doesn't match the resource's actual media-type
pub const OPF_066: &str = "OPF-066"; // an edupub page-list nav exists but no print-source is identified
pub const OPF_067: &str = "OPF-067"; // a metadata <link> target is also a manifest item
pub const OPF_086: &str = "OPF-086"; // warning: a deprecated rendition property/value or deprecated meta viewport
pub const OPF_086B: &str = "OPF-086b"; // same family, usage-level: a deprecated epub:type semantic value
pub const OPF_086C: &str = "OPF-086c"; // warning: a deprecated reserved prefix (xsd/msv/prism; epubcheck 5.4.0)
pub const OPF_087: &str = "OPF-087"; // epub:type value only restates its host element's own native semantic (usage)
pub const OPF_088: &str = "OPF-088"; // epub:type value isn't in the default vocabulary (usage)
pub const OPF_090: &str = "OPF-090"; // a non-preferred (but valid) Core Media Type is used (usage)
pub const OPF_077: &str = "OPF-077"; // the Data Navigation Document is referenced from the spine
pub const OPF_003: &str = "OPF-003"; // a container resource isn't listed in the manifest (usage)
pub const OPF_014: &str = "OPF-014"; // a content property (remote-resources/scripted/svg) is used but not declared
pub const OPF_015: &str = "OPF-015"; // a content property is declared but not needed
pub const OPF_016: &str = "OPF-016"; // a <rootfile> in container.xml has no full-path attribute
pub const OPF_017: &str = "OPF-017"; // a <rootfile>'s full-path attribute is empty
pub const OPF_018: &str = "OPF-018"; // a content property is declared but not needed (warning variant)
pub const OPF_018B: &str = "OPF-018b"; // same, but usage-level: the book uses scripting, which could reference a remote resource dynamically
pub const OPF_025: &str = "OPF-025"; // an attribute value must be a single token, not a list
pub const OPF_026: &str = "OPF-026"; // a meta property name is not well-formed
pub const OPF_027: &str = "OPF-027"; // an unknown/unprefixed value is used for a known-vocabulary attribute
pub const OPF_040: &str = "OPF-040"; // fallback references an unknown manifest id
pub const OPF_045: &str = "OPF-045"; // fallback references its own item id
pub const OPF_048: &str = "OPF-048"; // package is missing its required unique-identifier attribute
pub const OPF_047: &str = "OPF-047"; // the package document uses legacy OEBPS 1.2 syntax (warning)
pub const OPF_038: &str = "OPF-038"; // an OEBPS 1.2 package uses a modern content media-type (warning)
pub const OPF_039: &str = "OPF-039"; // an OEBPS 1.2 package uses a modern stylesheet media-type (warning)
pub const OPF_065: &str = "OPF-065"; // a refines chain forms a cycle
pub const OPF_070: &str = "OPF-070"; // a collection role used as a URL is not a valid URL
pub const OPF_071: &str = "OPF-071"; // an index collection links to a non-XHTML resource
pub const OPF_075: &str = "OPF-075"; // a preview collection link does not target an XHTML Content Document
pub const OPF_076: &str = "OPF-076"; // a preview collection link uses an EPUB CFI fragment
pub const OPF_073: &str = "OPF-073"; // a manifest resource's DOCTYPE external identifier is disallowed or mismatched
pub const OPF_074: &str = "OPF-074"; // two manifest items represent the same resource
pub const OPF_060: &str = "OPF-060"; // two container entry names collide after case-folding/NFC normalization
pub const OPF_085: &str = "OPF-085"; // a urn:uuid: dc:identifier isn't a valid UUID
pub const OPF_091: &str = "OPF-091"; // a manifest item href must not have a fragment identifier
pub const OPF_031: &str = "OPF-031"; // a guide reference is not declared in the manifest
pub const OPF_032: &str = "OPF-032"; // a guide reference targets a non-Content-Document resource
pub const OPF_035: &str = "OPF-035"; // a manifest item declares an HTML media-type instead of XHTML (warning)
pub const OPF_037: &str = "OPF-037"; // a manifest item uses a deprecated OEB 1.x media-type (warning)
pub const OPF_041: &str = "OPF-041"; // a fallback-style attribute references an unknown manifest item
pub const OPF_042: &str = "OPF-042"; // a spine item's media-type is an image (not a Content Document)
pub const OPF_052: &str = "OPF-052"; // a dc:creator/contributor role isn't a recognized MARC relator code
pub const OPF_053: &str = "OPF-053"; // a dc:date value doesn't follow recommended ISO 8601 syntax (warning, EPUB3)
pub const OPF_054: &str = "OPF-054"; // a dc:date value is empty or doesn't conform to ISO 8601 (error, EPUB2)
pub const OPF_055: &str = "OPF-055"; // a dc:title value is empty (warning)
pub const OPF_072: &str = "OPF-072"; // a dc metadata element is empty (usage, EPUB2)
pub const OPF_062: &str = "OPF-062"; // the Adobe page-map extension is in use (usage)
pub const OPF_064: &str = "OPF-064"; // a dc:type selected the validation profile (info)
pub const OPF_063: &str = "OPF-063"; // a page-map reference doesn't resolve to a real id (warning)
pub const OPF_092: &str = "OPF-092"; // a language tag is empty/whitespace or not well-formed
pub const OPF_093: &str = "OPF-093"; // a local link is missing its required media-type attribute
pub const OPF_097: &str = "OPF-097"; // a manifest resource that no document references (usage)
pub const OPF_096: &str = "OPF-096"; // non-linear content isn't reachable from the reading order
pub const OPF_096B: &str = "OPF-096b"; // same, but usage-level: the book uses scripting, which could add reachability dynamically
pub const OPF_098: &str = "OPF-098"; // a link target must not reference a manifest item id
pub const OPF_099: &str = "OPF-099"; // a manifest item references the package document itself
pub const OPF_100: &str = "OPF-100"; // a page-spread-* spine override on reflowable content (usage, epubcheck 5.4.0)

// --- CSS (via the styloria parser) ---
pub const CSS_001: &str = "CSS-001"; // use of the 'direction' or 'unicode-bidi' property
pub const CSS_002: &str = "CSS-002"; // @font-face 'src' has an empty url()
pub const CSS_007: &str = "CSS-007"; // a @font-face src names a non-Core-Media-Type font (info)
pub const CSS_005: &str = "CSS-005"; // a stylesheet link's class conflicts between alt style tags (usage)
pub const CSS_006: &str = "CSS-006"; // a 'position: fixed' declaration (usage)
pub const CSS_003: &str = "CSS-003"; // a stylesheet is UTF-16 encoded
pub const CSS_004: &str = "CSS-004"; // @charset value isn't utf-8 or utf-16
pub const CSS_008: &str = "CSS-008"; // CSS syntax error (a bad url goes to the url checks, as in epubcheck)
pub const CSS_015: &str = "CSS-015"; // an alternate stylesheet link is missing or has an empty title
pub const CSS_019: &str = "CSS-019"; // @font-face with an empty declaration block
pub const CSS_028: &str = "CSS-028"; // a @font-face declaration is present (usage)
pub const CSS_029: &str = "CSS-029"; // well-known media-overlay class used but its property isn't declared (usage)
// CSS-030 is not emitted: its condition is ADV-026 (below). EPUB 3.3 § 9.3.4's
// "must" is lowercase, so no requirement is broken (owner, 2026-11-28).

// --- ADV-*: advisory, and nobody says the book is wrong -----------------
//
// epubveri-owned, opt-in via --advisory, always Usage, never touches the
// verdict. **No specification requires these; the book is still wrong.** They
// never graduate: there is nobody to hand them to. See the module note.
pub const ADV_001: &str = "ADV-001"; // a declaration uses a property CSS does not define (usage)
pub const ADV_002: &str = "ADV-002"; // an at-rule uses a descriptor it does not define (usage); in EPUB 2 a CSS2 descriptor outside OPS's six is SPEC-012
// ADV-003 is reserved for the unknown-type-selector advisory (#28), deferred.
pub const ADV_003: &str = "ADV-003"; // a CSS type selector names an element no vocabulary defines (usage, #28)
pub const ADV_004: &str = "ADV-004"; // an EPUB 2 package document is written in EPUB 3 (usage, #62)
pub const ADV_009: &str = "ADV-009"; // two sibling nav entries land on one document, no fragment (usage, MobileRead #195)
pub const ADV_010: &str = "ADV-010"; // an EPUB 2 manifest resource nothing references (usage, MobileRead #221)
// ADV-011 is where epubcheck's verdict and the spec part ways for good: its
// DateParser accepts dates W3C-DTF does not, OPF-053/054 follow epubcheck, and
// the difference is reported here. EPUB 3 only *recommends* W3C-DTF and EPUB 2
// points at it, so the finding is always true and never a verdict. It will not
// graduate — epubcheck's leniency is long-standing, not a gap it is closing.
pub const ADV_011: &str = "ADV-011"; // dc:date epubcheck accepts but W3C-DTF does not (usage, 2,798-book report)
// ADV-012 is the same shape in CSS: epubcheck's scanner takes `.` plus any
// CSS 2.1 {name} as a class, so `span.-` passes there, while a class name has
// to be an identifier and browsers drop the rule. CSS-008 follows epubcheck.
pub const ADV_012: &str = "ADV-012"; // a class selector whose name is not a CSS identifier (usage, 2,798-book report)
// ADV-014: `<meta name="cover" content="X">` where no manifest item has the id
// X. No specification defines the convention (OPF 2.0.1's `meta` is a free
// name/content pair; EPUB 3.4 lists it as outdated), but calibre, Kindle and
// Adobe read `content` as a manifest id, so a value naming none is a broken
// reference by the only rule that gives the element a meaning. True every time
// it fires, and rare: 11 of 17,192 books carrying the meta in DNSB's library
// (MobileRead 374286 #370), none on our shelf. ADV-013 is not reused: it named a
// held, never-released advisory that the forum discussed by that number.
pub const ADV_014: &str = "ADV-014"; // cover meta names no manifest item (usage, MobileRead 374286 #362/#370)
// ADV-015 is ADV-012's shape again, for url(): CSS Syntax makes an unquoted
// url holding a space, a quote, a parenthesis, a control character or a bad
// escape a <bad-url-token>, which no browser loads. epubcheck's scanner reads
// up to the first `)` instead and checks what it read as an ordinary URL, so
// the verdict and the RSC ids follow that reading and this says what CSS says.
// True wherever it fires: no grammar accepts the token.
pub const ADV_015: &str = "ADV-015"; // an unquoted url() CSS reads as a bad-url token (usage)
// ADV-017 is ADV-012's shape for a whole selector: every token is a selector
// piece, but the shape breaks the Selectors grammar (`#1a`, `[x]p`,
// `p::before span`, `:nth-child(foo)`), so browsers drop the rule. epubcheck's
// selector grammar takes simple selectors in any order and leaves the
// pseudo-element rule as a TODO, so CSS-008 follows it. EPUB defers CSS to the
// W3C and w3c/publ-cg#69 leans against CSS validation, so this is not expected
// to graduate. styloria's `InvalidSelectorStructure` (0.13) draws the line.
pub const ADV_017: &str = "ADV-017"; // a selector whose shape CSS Selectors rejects (usage)
// ADV-019..023 are styloria 0.16's spec checks, and the ADV-017 shape again:
// CSS says a browser drops the construct, epubcheck 5.4.0 accepts it (probed
// 2026-10-22, scratchpad styloria-016-gate), and EPUB 3.3 §6.3.1.2 lets a
// style sheet "include any CSS properties" with no validity requirement, so
// no conformance rule is broken and none of them is a verdict. Vendor-prefixed
// names are never reported. They take the next numbers free on the line both
// advisory families share (018 is NEXT-018).
//
// ADV-021 is the top-level case only. An `@charset`, `@import` or
// `@namespace` *inside a block* is CSS-008, because epubcheck reports it.
pub const ADV_019: &str = "ADV-019"; // a pseudo-class or pseudo-element no CSS specification defines (usage)
pub const ADV_020: &str = "ADV-020"; // an at-rule no CSS specification defines (usage)
pub const ADV_021: &str = "ADV-021"; // an @import or @namespace after rules it must precede (usage)
pub const ADV_022: &str = "ADV-022"; // a media feature no specification defines (usage)
pub const ADV_023: &str = "ADV-023"; // an !important declaration inside a keyframe (usage)
// ADV-024 is the same shape for a value: CSS says to ignore a declaration whose
// value fits no grammar, epubcheck checks no value, and EPUB 3.3 asks nothing of
// one, so no verdict can hang on it. Owner's decision 2026-11-02, and it is the
// whole of styloria's grammar, not a keyword slice. styloria reports only a
// certain Invalid, never an Unknown. Its one id has three rule keys, because
// "not valid" is false on an EPUB 2 book for a value CSS2 takes, and EPUB 2 cites
// CSS2: `css.value.only_in_css2` says that, `css.value.unitless_number` names
// quirks mode, `css.value.invalid` is the rest. `params` is `[name, value]`, plus
// the at-rule's name when in one. See docs/DECISIONS.md.
pub const ADV_024: &str = "ADV-024"; // a declaration value its property or descriptor cannot take (usage)
// ADV-025: a reference names its file only once it is percent-decoded, as
// `Agatha%27nin.xhtml` names `Agatha'nin.xhtml`. Both tools find the file
// that way and report nothing; a reading system that compares the URLs finds
// two files (a Kobo counts the chapter twice: kepubverto, MobileRead 375668
// #29). EPUB 3 compares under the URL Standard (§ 4.6), EPUB 2 asks only for a
// percent-encoded reserved character (RFC 3986 § 2.2).
//
// **An advisory, not an error, on purpose** (owner, 2026-11-15). EPUB 3.3
// § 4.2.5 reads as a MUST ("after parsing, be equal to the content URL of an
// existing file"), but epubcheck's own test of that clause ("Allow
// percent-encoded URLs", `@xref:sec-container-iri`) calls
// `content%26001.xhtml` for `content&001.xhtml` valid, and the editors read
// a file name's URL as its percent-encoding (w3c/epub-specs#2077). So the
// two spellings name one file, and the verdict is epubcheck's. See
// `refspell.rs` and docs/DECISIONS.md.
pub const ADV_025: &str = "ADV-025"; // a reference names its file only once percent-decoded (usage)
// ADV-026 is CSS-030's condition: the package declares `media:active-class` or
// `media:playback-active-class`, and an overlaid content document has no CSS,
// linked or embedded. EPUB 3.3 § 9.3.4 asks creators to include one, but with
// a lowercase "must", which § 1.5 does not read as a requirement, so the book
// is valid (epub-test-books #701; w3c/epubcheck#1788; w3c/epub-specs#3125 asks
// whether that is meant). Should W3C capitalise it, this goes back to CSS-030
// as an error; an advisory never graduates otherwise.
pub const ADV_026: &str = "ADV-026"; // overlaid document has no CSS for the declared media-overlay classes (usage)

// --- NEXT-*: the specification already says it; epubcheck has not caught up --
//
// **Why this family starts at 005, and does not start over at 001** (owner's
// call, 2026-08-21). These four shipped as `ADV-005`..`ADV-008` in 0.9.13 and
// 0.9.14, and were announced under those codes in the CHANGELOG and on the
// MobileRead thread. Renumbering them to `NEXT-001`..`004` would have severed
// every one of those references for the sake of a tidier first line; keeping
// the numbers means `NEXT-005` is instantly recognisable as the thing the
// changelog called `ADV-005`. A family that visibly begins at 005 is a little
// odd on first sight and tells its own history on second, which is the better
// trade. `NEXT-001`..`004` will never exist.
//
// **Why they were split off at all.** Same severity, same flag, but a
// different claim: here a published specification *requires* it and epubcheck
// simply has not implemented it yet. They sit behind `--advisory` only because
// reporting what epubcheck does not is indistinguishable from a false positive
// to anyone diffing the two tools — not because the rule is our opinion.
//
// **These are temporary in principle and long-lived in practice.** They retire
// the day epubcheck ships the rule, moving to the default output under
// whatever ID epubcheck assigns. But EPUB 3.3 took 2.4 years from first
// Working Draft (2021-01-12) to Recommendation (2023-05-25); 3.4 is still a
// Candidate Recommendation Draft; and epubcheck's own 3.4 milestone is 8 open
// / 0 closed with no due date and no validation-code commit since 2025-09-02.
// "Temporary" here means years, which is exactly why the family earns a name
// of its own rather than a bracketed label.
//
// **Do not encode a spec version in the prefix.** `NEXT-` says "the next
// epubcheck reports this"; `EPUB34-` would age the moment 3.5 exists and would
// have to be renamed, which is the thing this split exists to avoid.
// **THE FIRST FAMILY GRADUATED ON 2026-09-17.** epubcheck 5.4.0 shipped every
// rule the four named, so each now reports under epubcheck's own id, in the
// default output, unflagged:
//
// | was | now | upstream |
// |---|---|---|
// | `NEXT-005` page-spread on reflowable | `OPF-100` (usage) | #1652 |
// | `NEXT-006` layout override beside roll | `RSC-005` (error) | roll support |
// | `NEXT-007` roll item without ICB dimensions | `HTM-046`/`HTM-056` (error) | roll support |
// | `NEXT-008` 3.4 deprecations | `OPF-086`/`OPF-086c` (warning) | #1649 |
//
// **The note above predicted this would take years** — "EPUB 3.3 took 2.4
// years … 'temporary' here means years" — and it took five weeks. The
// reasoning was sound and the estimate was not, which is worth remembering
// the next time a deferral is priced by how slow a standards body has been.
//
// The numbers are not reused, and the two families share one number line
// (see `the_two_advisory_families_never_reuse_a_number`), so the next
// spec-ahead check after them took the next number free across both: 016.
// `NEXT-007` left no id behind at all — the rule it asked (are a roll item's
// ICB dimensions set) is now asked by the fixed-layout viewport family,
// because 5.4.0 makes a roll spine item fixed-layout.
//
// **THE SECOND GRADUATION, 2026-11-08, and the family is closed.** Baris:
// the specification decides the verdict, in both directions (DECISIONS,
// "Spec decides"). A rule a specification requires is no longer held behind
// `--advisory` until epubcheck catches up, so `NEXT-*` has nothing left to
// hold. Both members returned to the epubcheck id whose message names the
// fault, at the severity the spec gives, in the default output; each is in
// AGENTS.md, "Known differences from epubcheck":
//
// | was | now | why |
// |---|---|---|
// | `NEXT-016` compressed `mimetype` | `PKG-007` (error) | EPUB 3.3 §4.3.3 MUST NOT compress; epubcheck compares only the inflated contents |
// | `NEXT-018` bad url() inside another CSS function | `RSC-007`/`008`/`026`/`030` (error) | `CSSHandler.registerURIs` reads only top-level components |
//
// A spec rule with no epubcheck id at all is `SPEC-*`, below, not `NEXT-*`:
// consumers read `NEXT-*` as an advisory. The `spec-ahead` token stays in
// the envelope's vocabulary, unused, so a consumer that lists it keeps
// working. No number is reused.

/// What an `ADV-*` finding is grounded in. **Two different claims live in the
/// advisory family and they justify themselves differently**, which until now
/// was only legible in the comments above.
///
/// The distinction is not cosmetic. It says whether a finding is *going to
/// become* an error, or never will — and those are different things to show a
/// user. An editor integration in particular wants to present "epubcheck will
/// report this once it catches up" differently from "nobody says this is
/// wrong, but you may want to look".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvisoryBasis {
    /// **A published specification requires it and epubcheck has not
    /// implemented it yet.** Pure catch-up: these are behind `--advisory` only
    /// because reporting what epubcheck does not is indistinguishable from a
    /// false positive to anyone diffing the two tools. **They are temporary by
    /// design** — when epubcheck ships the rule, the finding moves to the
    /// default output under whatever ID epubcheck assigns, and its `ADV-*` code
    /// retires.
    SpecAhead,
    /// **No specification requires it, but the book is still wrong** — either
    /// nothing says anything, or a specification only recommends the form the
    /// book departs from and epubcheck's verdict is the lenient one (ADV-011).
    /// These never graduate; they are ours permanently. The bolder of the two claims
    /// — nobody is late, we are looking where no one looks — so the bar for an
    /// advisory applies to them most strictly: the finding must be true
    /// every time it fires, and worded as an observation rather than a verdict.
    SpecSilent,
}

impl AdvisoryBasis {
    /// The stable token published in the machine envelope.
    pub fn as_str(self) -> &'static str {
        match self {
            AdvisoryBasis::SpecAhead => "spec-ahead",
            AdvisoryBasis::SpecSilent => "spec-silent",
        }
    }
}

/// The basis of an `ADV-*` id, or `None` for anything else.
///
/// **Derived from the prefix, not from a table.** Since the two bases have
/// their own ID families the classification cannot drift from the code a user
/// sees — which is the whole reason the families were split. The function
/// stays because a consumer reading the JSON envelope should not have to know
/// our prefix convention to route on the distinction.
pub fn advisory_basis(id: &str) -> Option<AdvisoryBasis> {
    if id.starts_with("NEXT-") {
        Some(AdvisoryBasis::SpecAhead)
    } else if id.starts_with("ADV-") {
        Some(AdvisoryBasis::SpecSilent)
    } else {
        None
    }
}

// --- SPEC-*: the specification requires it, and epubcheck has no id for it --
//
// Owner's call, 2026-11-08: the specification decides the verdict, in both
// directions (docs/DECISIONS.md, "Spec decides"). A rule a specification
// states with MUST / MUST NOT that epubcheck does not check, and for which
// epubcheck defines no message id, reports under `SPEC-*`: an **ordinary
// finding** at the severity the keyword gives, in the default output, with
// no `advisory_basis`. That is why it is not `NEXT-*`: consumers (our Sigil
// and calibre plugins among them) read `NEXT-*` as an advisory at usage
// severity, and an error filed there would be shown as one.
//
// Each comment cites its clause, and each finding is listed in AGENTS.md,
// "Known differences from epubcheck". If epubcheck later ships the rule, the
// finding moves to epubcheck's id, as `NEXT-*` did. Numbers are never reused.
//
// SPEC-001: `encryption.xml` declares encrypted a file that may never be:
// `mimetype`, the six `META-INF` files, or a package document. EPUB 3.3
// § 4.2.6.3.2.1, OCF 2.0.1 § 3.5.2. epubcheck 5.4.0 has no check for the list.
pub const SPEC_001: &str = "SPEC-001"; // EPUB 3.3 §4.2.6.3.2.1: a file that must never be encrypted is declared encrypted (error)
// SPEC-002: OPF 2.0.1 § 2.3.1.1, an EPUB 2 manifest item of a non-core type,
// not an embedded font and not used by the spine or a document, with no
// fallback. SPEC-003: OPF 2.0.1 § 2.4.1.2, the NCX item carries fallback
// information. epubcheck 5.4.0 has neither check.
pub const SPEC_002: &str = "SPEC-002"; // OPF 2.0.1 §2.3.1.1: an unused non-core item has no fallback (error)
pub const SPEC_003: &str = "SPEC-003"; // OPF 2.0.1 §2.4.1.2: the NCX item carries fallback information (error)
// SPEC-004: a local file header's "version needed to extract" is not 10, 20
// or 45. EPUB 3.3 § 4.3.2 and OCF 2.0.1 § 4: "In the local file header table,
// … MUST set the 'version needed to extract' fields to the values 10, 20 or
// 45". SPEC-005: a file name longer than 255 bytes in UTF-8. EPUB 3.3
// § 4.2.3, "File names MUST NOT exceed 255 bytes", and OCF 2.0.1 § 3.3.
// epubcheck 5.4.0 has neither check.
pub const SPEC_004: &str = "SPEC-004"; // EPUB 3.3 §4.3.2: "version needed to extract" is not 10, 20 or 45 (error)
pub const SPEC_005: &str = "SPEC-005"; // EPUB 3.3 §4.2.3: a file name exceeds 255 bytes (error)
// SPEC-006: the manifest lists the `mimetype` file. EPUB 3.3 § 4.2.2: "Files
// in the META-INF directory and the mimetype file are not publication
// resources so MUST NOT be listed in the manifest". The META-INF half is
// epubcheck's PKG-025; epubcheck 5.4.0 has no check for `mimetype`.
pub const SPEC_006: &str = "SPEC-006"; // EPUB 3.3 §4.2.2: the manifest lists the mimetype file (error)
// SPEC-007: an entry sets general purpose bit 3 but no data descriptor
// follows its data. SPEC-008: a central directory header points at no local
// file header. EPUB 3.3 § 4.3.2 "uses the ZIP format as specified by" the
// ZIP application note, whose § 4.3.9.1 says the descriptor "MUST exist if
// bit 3 of the general purpose bit flag is set" and § 4.3.2 that "Each
// 'local file header' MUST be accompanied by a corresponding 'central
// directory header' record". OCF 2.0.1 § 4 rests on the same application
// note, so both apply at EPUB 2 too. epubcheck 5.4.0 has neither check.
pub const SPEC_007: &str = "SPEC-007"; // ZIP APPNOTE §4.3.9.1 via EPUB 3.3 §4.3.2: bit 3 set, no data descriptor (error)
pub const SPEC_008: &str = "SPEC-008"; // ZIP APPNOTE §4.3.2 via EPUB 3.3 §4.3.2: a central directory header points at no local header (error)
// SPEC-009: the text of an EPUB 2 content or package document is not in
// Unicode Normalization Form C. OPS 2.0.1 § 1.3.6 and OPF 2.0.1 § 1.3.4: "it is
// required that Unicode Normalization Form C (NFC) be used". EPUB 3 has no such
// rule. epubcheck 5.4.0 has no check.
pub const SPEC_009: &str = "SPEC-009"; // OPS 2.0.1 §1.3.6, OPF 2.0.1 §1.3.4: EPUB 2 text is not in NFC (error)
// SPEC-010: an EPUB 2 Out-Of-Line XML Island item (an XML document outside
// OPS's types, in the spine or with `fallback-style`) has no
// `required-namespace`. OPF 2.0.1 § 2.3.1.2. epubcheck 5.4.0 has no check.
pub const SPEC_010: &str = "SPEC-010"; // OPF 2.0.1 §2.3.1.2: an XML island item has no required-namespace (error)
// SPEC-011: an EPUB 2 XHTML `ops:case` uses an Extended Module (ruby, forms,
// server-side image map, intrinsic events) with no `required-modules`.
// OPS 2.0.1 § 2.6.3.1.2.2. epubcheck 5.4.0 has no check.
pub const SPEC_011: &str = "SPEC-011"; // OPS 2.0.1 §2.6.3.1.2.2: an XHTML ops:case uses an Extended Module without required-modules (error)
// SPEC-012: an EPUB 2 `@font-face` uses a CSS2 descriptor outside the six
// OPS lists. OPS 2.0.1 § 3.4, "authors must not use any other descriptors".
// epubcheck 5.4.0 has no check.
pub const SPEC_012: &str = "SPEC-012"; // OPS 2.0.1 §3.4: an @font-face descriptor outside OPS's six (error)
// SPEC-013: an EPUB 2 DTBook document holds inline SVG or an `ops:switch`.
// OPS 2.0.1 §§ 2.5.1 and 1.4.1.1. Not DTBook validation. epubcheck 5.4.0 has
// no check.
pub const SPEC_013: &str = "SPEC-013"; // OPS 2.0.1 §2.5.1, §1.4.1.1: a DTBook document uses inline SVG or an XML island (error)
// SPEC-014: an EPUB 2 manifest item other than the package document uses
// the `.opf` extension. OPF 2.0.1 § 1.4.1.2. epubcheck 5.4.0 has no check.
pub const SPEC_014: &str = "SPEC-014"; // OPF 2.0.1 §1.4.1.2: a file other than the package document uses .opf (error)
// SPEC-015: an EPUB 2 guide `reference` `type` is neither one of OPF 2.0.1's
// list (case-sensitive) nor begins with `other.`. OPF 2.0.1 § 2.6.
// epubcheck 5.4.0 has no check.
pub const SPEC_015: &str = "SPEC-015"; // OPF 2.0.1 §2.6: a guide type is unlisted and not "other." (error)
// SPEC-016: an EPUB 2 NCX `head` has no `dtb:uid` (or `dtb:id`) meta.
// OPF 2.0.1 § 2.4.2. epubcheck 5.4.0 has no check.
pub const SPEC_016: &str = "SPEC-016"; // OPF 2.0.1 §2.4.2: the NCX has no dtb:uid meta (error)
// SPEC-017: an EPUB 2 `tours/tour/site` href that is not an OPS Content
// Document in the manifest. OPF 2.0.1 § 2.5. epubcheck 5.4.0 has no check.
pub const SPEC_017: &str = "SPEC-017"; // OPF 2.0.1 §2.5: a tour site does not refer to an OPS Content Document in the manifest (error)

// --- Resource limits (epubveri-owned; see the module note) ---
//
// The second epubveri-owned family, and owned for the same reason `ADV-*`
// is: epubcheck defines no code for these because it has no such limit
// (it streams), and inventing a `PKG-0xx` it doesn't define is exactly what
// the module note above forbids. Unlike `ADV-*` these are **not** advisory
// - they are always reported and do affect the exit code, because each one
// means a resource went unchecked. A distinct family keeps that visible:
// a `LIM-*` line says "epubveri declined to process this", never "epubcheck
// would report this".
pub const LIM_001: &str = "LIM-001"; // a resource exceeds ocf::MAX_ENTRY_BYTES and was not checked
pub const LIM_002: &str = "LIM-002"; // the publication exceeds ocf::MAX_BOOK_BYTES in total; a resource was not checked

// --- Media Overlays (SMIL) ---
pub const MED_003: &str = "MED-003"; // a <picture> element's own <img> fallback references a foreign resource
pub const MED_004: &str = "MED-004"; // an image resource is corrupt
pub const MED_005: &str = "MED-005"; // <audio> resource is not a Core Media Type
pub const MED_007: &str = "MED_007"; // a <picture> <source> references a foreign resource with no type attribute
pub const MED_008: &str = "MED-008"; // clipBegin is after clipEnd
pub const MED_009: &str = "MED-009"; // clipBegin equals clipEnd
pub const MED_010: &str = "MED_010"; // content doc's ids aren't covered by its declared overlay
pub const MED_011: &str = "MED_011"; // content doc is referenced by more than one overlay
pub const MED_012: &str = "MED_012"; // content doc is referenced by the wrong overlay
pub const MED_013: &str = "MED_013"; // content doc declares an overlay that doesn't reference it
pub const MED_014: &str = "MED_014"; // <audio src> has a URL fragment (use clipBegin/clipEnd instead)
pub const MED_015: &str = "MED_015"; // SMIL <text> order doesn't match the content doc's DOM order
pub const MED_016: &str = "MED_016"; // media:duration total doesn't match the sum of overlay durations
pub const MED_017: &str = "MED_017"; // scheme-based fragment on an XHTML media-overlay text target
pub const MED_018: &str = "MED_018"; // invalid SVG fragment identifier on a media-overlay text target

// --- Navigation document ---
// NAV-001 is deliberately never emitted - dead in epubcheck (see the comment
// at the removed call site in opf.rs). The constant stays so the tests that
// assert its *absence* name it rather than a string literal.
pub const NAV_001: &str = "NAV-001";
pub const NAV_003: &str = "NAV-003"; // edupub publication with a pagination source but no page-list nav
pub const NAV_004: &str = "NAV-004"; // edupub: nav heading hierarchy incomplete (sections != toc links) (usage)
pub const NAV_005: &str = "NAV-005"; // edupub: content has <audio> but the nav has no `loa` (usage)
pub const NAV_006: &str = "NAV-006"; // edupub: content has <figure> but the nav has no `loi` (usage)
pub const NAV_007: &str = "NAV-007"; // edupub: content has <table> but the nav has no `lot` (usage)
pub const NAV_008: &str = "NAV-008"; // edupub: content has <video> but the nav has no `lov` (usage)
pub const NAV_009: &str = "NAV-009"; // region-based nav target isn't a fixed-layout document
pub const NAV_010: &str = "NAV-010"; // external link in a toc/page-list/landmarks nav
pub const NAV_011: &str = "NAV-011"; // toc nav link order doesn't match reading order

// --- NCX (EPUB 2 table of contents) ---
pub const NCX_001: &str = "NCX-001"; // dtb:uid doesn't match the package's dc:identifier
pub const NCX_004: &str = "NCX-004"; // dtb:uid has leading or trailing whitespace (usage)
pub const NCX_006: &str = "NCX-006"; // an empty docTitle/navLabel text element

// --- Fixed-layout viewport/viewBox ---
pub const HTM_045: &str = "HTM-045"; // an empty href="" points the document at itself (usage)
pub const HTM_046: &str = "HTM-046"; // fixed-layout XHTML doc has no viewport meta
pub const HTM_047: &str = "HTM-047"; // viewport content has a blank value after '='
pub const HTM_048: &str = "HTM-048"; // fixed-layout SVG doc's root <svg> has no viewBox
pub const HTM_056: &str = "HTM_056"; // viewport content is missing the width or height key
pub const HTM_057: &str = "HTM_057"; // viewport width/height value fails the format grammar
pub const HTM_059: &str = "HTM_059"; // viewport width or height key appears more than once
// epubcheck has no bare `HTM-060`: `MessageId` declares only `HTM_060a` and
// `HTM_060b`. Mirrored, because the whole point of adopting the ID scheme is
// that a toolchain grepping epubcheck's output finds ours; we shipped
// `HTM-060`, which matches nothing.
//
// **And the underscore is not local to this pair — it is a contiguous block of
// 21 ids**, `HTM_053`..`HTM_061` and `MED_006`..`MED_018`, every one of which
// epubcheck prints with an underscore where its neighbours (`HTM-052`,
// `OPF-086b`) use a hyphen. Nothing in the source explains the switch; it
// simply happens partway down `MessageId.java` and is load-bearing anyway,
// since the printed value is what a grep sees.
//
// This comment was written for the pair and applied only to the pair, while
// `HTM_056`/`057`/`059` sat three lines above it spelling the same block with
// hyphens. Seventeen ids were wrong for as long as this file has existed.
// `epubcheck_spells_this_block_with_underscores` below is the tripwire, and
// the habit it encodes is the reusable half: **when a rule is discovered
// through one instance, ask what class the instance belongs to before
// writing it down.**
pub const HTM_060A: &str = "HTM_060a"; // a secondary viewport meta in a fixed-layout doc (usage)
pub const HTM_060B: &str = "HTM_060b"; // a viewport meta in a reflowable doc (usage)

// --- XML/encoding/doctype, misc attributes ---
pub const HTM_010: &str = "HTM-010"; // an unrecognized epub: namespace URI is bound (informative)
pub const HTM_025: &str = "HTM-025"; // a URL uses an unregistered scheme
pub const HTM_001: &str = "HTM-001"; // XML declaration has version="1.1" (only 1.0 is allowed)
pub const HTM_003: &str = "HTM-003"; // an entity is declared SYSTEM/PUBLIC (external)
pub const HTM_004: &str = "HTM-004"; // a DOCTYPE has a PUBLIC identifier (obsolete)
pub const HTM_007: &str = "HTM-007"; // ssml:ph attribute with an empty/blank value
pub const HTM_009: &str = "HTM-009"; // the OPF document has a DOCTYPE
pub const HTM_054: &str = "HTM_054"; // custom attribute uses a reserved (w3.org/idpf.org) namespace
pub const HTM_055: &str = "HTM_055"; // a discouraged element (base/embed/rp) is used (usage)
pub const HTM_058: &str = "HTM_058"; // content document isn't UTF-8 encoded
pub const HTM_061: &str = "HTM_061"; // an invalid data-* attribute name
pub const HTM_062: &str = "HTM_062"; // SVG xlink:href with no href beside it (usage, epubcheck 5.4.0)
pub const HTM_063: &str = "HTM_063"; // SVG xlink:href and href disagree (usage, epubcheck 5.4.0)

// --- Extension profiles: EDUPUB, Region-Based Navigation ---
pub const HTM_051: &str = "HTM-051"; // HTML5 microdata attribute in an edupub content document
pub const HTM_052: &str = "HTM-052"; // region-based nav found outside the Data Navigation Document

// --- Accessibility ---
pub const ACC_009: &str = "ACC-009"; // MathML markup has no alternative text (usage)
pub const ACC_011: &str = "ACC-011"; // an SVG link has no accessible label (usage)

// --- EPUB Dictionaries & Glossaries 1.0 ---
pub const RSC_021: &str = "RSC-021"; // a search-key-group href targets an incompatible resource type
pub const OPF_078: &str = "OPF-078"; // dc:type=dictionary but no content document has dictionary content
pub const OPF_079: &str = "OPF-079"; // dictionary content detected, but dc:type=dictionary isn't declared (usage)
pub const OPF_080: &str = "OPF-080"; // a Search Key Map document's file name doesn't end in .xml (usage)
pub const OPF_081: &str = "OPF-081"; // a dictionary collection link target isn't declared in the manifest
pub const OPF_082: &str = "OPF-082"; // a dictionary collection contains more than one Search Key Map Document
pub const OPF_083: &str = "OPF-083"; // a dictionary collection contains no Search Key Map Document
pub const OPF_084: &str = "OPF-084"; // a dictionary collection link targets neither a Search Key Map nor an XHTML doc

// --- D-vocabularies: prefix attribute / vocabulary association ---
// Real epubcheck's feature-file scenarios label several distinct
// sub-conditions "OPF-004c"/"OPF-007a"/"OPF-007b"/"OPF-007c" - but (like
// the earlier "HTM-060a" case) these are Gherkin-authoring sub-case
// labels, not real distinct message IDs: the corpus harness's own
// `ID_RE` (`harness/src/corpus.rs`) strips the trailing lowercase letter
// when parsing expectations,
// so the real, scored ID is plain OPF-004/OPF-007 in every case.
// epubcheck's `PrefixDeclarationParser` is a character-level state machine and
// each state reports its own code. The bare OPF-004 is leading/trailing
// whitespace around the whole value; the lettered ones are per-mapping faults.
pub const OPF_004: &str = "OPF-004"; // the prefix attribute value has a syntax error
pub const OPF_004A: &str = "OPF-004a"; // a mapping has no prefix before its colon
pub const OPF_004B: &str = "OPF-004b"; // the prefix is not an NCName
pub const OPF_004C: &str = "OPF-004c"; // the prefix is not immediately followed by a colon
pub const OPF_004D: &str = "OPF-004d"; // no space between the colon and the URI
pub const OPF_004E: &str = "OPF-004e"; // illegal whitespace between the prefix and its URI
pub const OPF_004F: &str = "OPF-004f"; // illegal whitespace between two mappings
pub const OPF_028: &str = "OPF-028"; // an undeclared (and non-reserved) prefix is used
pub const OPF_089: &str = "OPF-089"; // an "alternate" link is combined with another rel keyword
pub const OPF_094: &str = "OPF-094"; // a "record"/"voicing" link is missing a media-type
pub const OPF_095: &str = "OPF-095"; // a "voicing" link's media-type isn't an audio type

#[cfg(test)]
mod tests {
    use super::*;

    /// **epubcheck prints one contiguous block of ids with an underscore**,
    /// and ours must match it character for character: a toolchain grepping
    /// its output for `MED_013` has to find our finding too, which is the
    /// entire reason this project adopted the ID scheme instead of inventing
    /// one.
    ///
    /// The block is `HTM_053`..`HTM_063` and `MED_006`..`MED_018`, read off
    /// `MessageId.java` (5.4.0 added `HTM_062`/`HTM_063` to it). `HTM_053` and
    /// `MED_006` are not implemented here, so 21 of the 23 appear below.
    ///
    /// This test exists because the rule was known and applied to two ids out
    /// of nineteen — the comment on `HTM_060A` stated it correctly while the
    /// seventeen others, three of them within three lines of it, spelled the
    /// same block with hyphens. No instrument could see it: the corpus and
    /// `compare` regexes both accept `[-_]`, so every one of the seventeen
    /// scored as a match against epubcheck's differently-spelled id.
    #[test]
    fn epubcheck_spells_this_block_with_underscores() {
        const UNDERSCORED: &[&str] = &[
            "HTM_054", "HTM_055", "HTM_056", "HTM_057", "HTM_058", "HTM_059", "HTM_060a",
            "HTM_060b", "HTM_061", "HTM_062", "HTM_063", "MED_007", "MED_010", "MED_011",
            "MED_012", "MED_013", "MED_014", "MED_015", "MED_016", "MED_017", "MED_018",
        ];

        let declared: Vec<String> = include_str!("ids.rs")
            .lines()
            .filter(|l| l.trim_start().starts_with("pub const "))
            .filter_map(|l| l.split('"').nth(1).map(str::to_owned))
            .collect();
        assert!(declared.len() > 200, "parser broke: {}", declared.len());

        let found: Vec<&String> = declared.iter().filter(|id| id.contains('_')).collect();
        let expected: Vec<&str> = {
            let mut v = UNDERSCORED.to_vec();
            v.sort_unstable();
            v
        };
        let mut got: Vec<&str> = found.iter().map(|s| s.as_str()).collect();
        got.sort_unstable();

        assert_eq!(
            got, expected,
            "the set of underscore-spelled ids drifted from epubcheck's block"
        );
    }

    /// Every advisory constant declared in this file, as `(rust_name, id)`.
    fn advisory_constants() -> Vec<(String, String)> {
        include_str!("ids.rs")
            .lines()
            .filter_map(|l| {
                let t = l.trim();
                let name = t
                    .strip_prefix("pub const ADV_")
                    .map(|r| format!("ADV_{}", r.split(':').next().unwrap_or("")))
                    .or_else(|| {
                        t.strip_prefix("pub const NEXT_")
                            .map(|r| format!("NEXT_{}", r.split(':').next().unwrap_or("")))
                    })?;
                let id = t.split('"').nth(1)?.to_string();
                Some((name, id))
            })
            .collect()
    }

    /// A constant's name and its id must agree on the family.
    ///
    /// Cheap, and it catches the copy-paste that a prefix-derived
    /// classification would otherwise turn into a silent misfiling:
    /// `pub const NEXT_010: &str = "ADV-010"` would classify as spec-silent
    /// while every reader of the source believes otherwise.
    #[test]
    fn an_advisory_constants_name_agrees_with_its_id() {
        let consts = advisory_constants();
        // Both `NEXT-*` generations have graduated (5.4.0, then the
        // spec-decides rule); only `ADV-*` is left. The floor is a parser guard, not a target — it
        // moved 9 → 6 for that reason.
        assert!(consts.len() >= 6, "parser broke: {consts:?}");
        for (name, id) in &consts {
            let expected = if name.starts_with("NEXT_") {
                "NEXT-"
            } else {
                "ADV-"
            };
            assert!(
                id.starts_with(expected),
                "{name} declares {id:?}; expected the {expected} family"
            );
            assert_eq!(
                advisory_basis(id).map(|b| b.as_str()),
                Some(if expected == "NEXT-" {
                    "spec-ahead"
                } else {
                    "spec-silent"
                }),
                "{name} classifies wrongly"
            );
        }
    }

    /// **The families share one number line and must not collide.** They were
    /// split out of a single sequence (`NEXT-*` begins at 005 because those
    /// four shipped as `ADV-005`..`008`), so the next advisory of either kind
    /// has to take the next free number across *both*, not the next free
    /// number in its own family. Two findings numbered `007` would be a
    /// permanent ambiguity in every changelog and forum post that mentions
    /// "007".
    #[test]
    fn the_two_advisory_families_never_reuse_a_number() {
        let mut seen: Vec<(String, String)> = Vec::new();
        for (name, id) in advisory_constants() {
            let n = id.rsplit('-').next().unwrap_or_default().to_string();
            if let Some((other, other_id)) = seen
                .iter()
                .find(|(_, i)| i.rsplit('-').next().unwrap_or_default() == n)
            {
                panic!("{name} ({id}) reuses the number in {other} ({other_id})");
            }
            seen.push((name, id));
        }
    }

    /// **A `NEXT-*` check names the specification it is ahead of; an `ADV-*`
    /// check does not.** This is the only machine check on the thing that can
    /// actually go wrong now that classification is prefix-derived: filing a
    /// spec-mandated rule under `ADV-`, or an opinion of ours under `NEXT-`.
    ///
    /// The proxy is the comment on the constant, which is where every one of
    /// these already states its grounds — the four spec-ahead checks open with
    /// `EPUB 3.4:` and their messages do too. A convention held by habit is
    /// one bad day from being lost; this makes it a rule.
    #[test]
    fn only_spec_ahead_checks_cite_a_specification_version() {
        for line in include_str!("ids.rs").lines() {
            let t = line.trim();
            let Some(rest) = t
                .strip_prefix("pub const ADV_")
                .map(|r| ("ADV", r))
                .or_else(|| t.strip_prefix("pub const NEXT_").map(|r| ("NEXT", r)))
            else {
                continue;
            };
            let (family, decl) = rest;
            let cites_spec = decl.contains("EPUB 3.");
            match family {
                "NEXT" => assert!(
                    cites_spec,
                    "a NEXT-* check must say which specification requires it: {t}"
                ),
                _ => assert!(
                    !cites_spec,
                    "an ADV-* check cites a specification version, so it is \
                     probably spec-ahead and belongs in NEXT-*: {t}"
                ),
            }
        }
    }
}
