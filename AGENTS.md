# epubveri: detail for code agents and maintainers

`README.md` is the short introduction. This file holds the detail and is kept
true at every release. API docs: <https://docs.rs/epubveri>. Past changes:
`CHANGELOG.md`.

Figures below name the versions they were measured on. If you need one for a
claim, run the tool that produces it (see [Measuring](#measuring)).

## Scope

epubveri validates EPUB files: a pure-Rust, JVM-free alternative to
[epubcheck](https://github.com/w3c/epubcheck), W3C's validator, written in Java.
It ships as a library and a CLI (crate `epubveri`) and a WebAssembly package
(`@veripublica/epubveri-wasm`), released together under one version.

It covers the container (OCF), the package document (OPF), content documents
(XHTML, SVG, MathML, CSS, navigation, NCX), and these extensions when a book
declares them: Media Overlays, EDUPUB, Dictionaries and Glossaries, Indexes,
Previews, Fixed Layout, Region-Based Navigation and Multiple Renditions.

Rules the code follows:

- **It reports the same message IDs as epubcheck, in its own wording.**
  Wording, line order and columns can change between releases. IDs and `rule`
  keys are stable.
- **The specification decides the verdict, not epubcheck.** A broken MUST or
  MUST NOT is an error and a broken SHOULD a warning, including where
  epubcheck says nothing; what the specification allows passes, including
  where epubcheck rejects it. Each such finding cites its clause and must be
  true every time it fires.
- **Every departure from epubcheck is listed** under
  [Known differences from epubcheck](#known-differences-from-epubcheck), with
  the clause and the upstream issue. Where the specification is silent,
  epubveri follows epubcheck.
- **`--advisory` holds only what no specification requires.** Those findings
  never change the verdict or the exit code.
- **An advisory must be true every time it fires,** and is worded as an
  observation, not a verdict.
- **The library never filters.** `validate_bytes` returns every finding at
  every severity, and rules that consumers dispatch on can sit below error
  severity. Filtering belongs at display.
- **It parses independently.** It shares no parser with the tools it judges.
- **It has no C dependencies and no JVM.** The code must also build for
  `wasm32-unknown-unknown`.

## Known differences from epubcheck

Each line is a place where epubveri follows the specification and epubcheck
5.4.0 does not, with the clause and the upstream issue.

- **A `nav` element with `aria-label` or `aria-labelledby` passes.** EPUB 3.3
  allows ARIA naming on `nav`; epubcheck 5.4.0 rejects it
  ([w3c/epubcheck#1726](https://github.com/w3c/epubcheck/issues/1726)).
- **Elements and attributes from other namespaces in `container.xml` are
  ignored.** EPUB 3.3 § 4.2.6.3.1 and OCF 2.0.1 § 3.5.1 validate the file
  after removing them; epubcheck 5.4.0 reports them as RSC-005
  ([w3c/epubcheck#1754](https://github.com/w3c/epubcheck/issues/1754)).
- **An `svg` element directly inside an SVG `title` is RSC-005.** EPUB 3.3
  § 6.2.3: "the markup MUST contain only elements declared in the HTML
  namespace". epubcheck 5.4.0 accepts it, as flow content
  ([w3c/epubcheck#1759](https://github.com/w3c/epubcheck/issues/1759)).
- **An `hgroup` in a restricted `nav` is RSC-005.** EPUB 3.3 § 7.3 gives the
  heading as "h1-h6"; epubcheck 5.4.0 also accepts `hgroup`
  ([w3c/epubcheck#1758](https://github.com/w3c/epubcheck/issues/1758)).
- **A `nav` of another type needs no heading.** EPUB 3.3 § 7.3 has "h1-h6
  [0 or 1]" and § 7.4.5 adds nothing; epubcheck 5.4.0 reports RSC-005
  ([w3c/epubcheck#1758](https://github.com/w3c/epubcheck/issues/1758)).
- **`dc-metadata` and `x-metadata` pass in EPUB 2.** OPF 2.0.1 § 2.2 deprecates
  them and keeps them; epubcheck 5.4.0 reports OPF-049
  ([w3c/epubcheck#1761](https://github.com/w3c/epubcheck/issues/1761)).
- **An `img` with no `alt` in EPUB 3 is RSC-005,** with HTML's own exceptions.
  HTML 4.8.4.4.15 and EPUB 3.3 § 6.1.2; epubcheck 5.4.0 is silent
  ([w3c/epubcheck#1760](https://github.com/w3c/epubcheck/issues/1760)).
- **`rb` and `rtc` are RSC-005 in EPUB 3,** and so is a `ruby` inside the base of
  another unless it is the whole base. HTML 16.2 lists `rb` and `rtc` among the
  elements that "must not be used by authors", and 4.5.10 gives the content of
  `ruby`; EPUB 3.3 § 6.1.2. epubcheck 5.4.0 accepts both.
- **EPUB 2: OPF-092 on a malformed `dc:language`, RSC-005 on an `ncx` with no
  `version`, SPEC-002 and SPEC-003.** OPF 2.0.1 §§ 2.2.12, 2.4.1.2, 2.3.1.1 and
  2.4.1.2; epubcheck 5.4.0 reports none of them
  ([w3c/epubcheck#1761](https://github.com/w3c/epubcheck/issues/1761)).
- **A compressed `mimetype` is PKG-007, an error.** EPUB 3.3 § 4.3.3: "EPUB
  creators MUST NOT compress or encrypt the `mimetype` file". epubcheck 5.4.0
  compares only the inflated contents
  ([w3c/epubcheck#1779](https://github.com/w3c/epubcheck/issues/1779)).
- **A bad `url()` inside another CSS function is reported** as at the top
  level, such as `image-set(url(a.png) 1x)` naming a missing file, and so is
  `image-set("a.png" 1x)` (CSS Images 4: "Each `<string>` inside image-set()
  represents a `<url>`"): its target
  (RSC-007, RSC-008, RSC-026 or RSC-030), its form (RSC-020, RSC-033; EPUB 3.3
  § 4.2.5) and a remote target (RSC-006, and OPF-014 without the
  `remote-resources` property; §§ 3.6 and 5.6.2.1). CSS reads the url, and
  EPUB 3.3 asks the same of every resource a publication uses. epubcheck 5.4.0
  reads only a declaration's top-level components
  ([w3c/epubcheck#1743](https://github.com/w3c/epubcheck/issues/1743)). Two
  questions stay top-level only: RSC-032, since `image-set()` can carry its
  own fallback, and CSS-002, which is epubcheck's rule.
- **EPUB 2: a name in a cell's `headers` that is no id in the document is
  RSC-005.** OPS 2.0.1 § 1.4.1.2: an XHTML document is "a valid XML document"
  against the XHTML 1.1 DTD, which types `headers` as IDREFS, and XML 1.0
  § 3.3.1 has each match an ID. epubcheck 5.4.0 checks only the syntax
  ([w3c/epubcheck#1795](https://github.com/w3c/epubcheck/issues/1795)).
- **EPUB 2: `target` on `a`, `area` and `base`, and the elements `iframe` and
  `applet`, are RSC-005.** OPS 2.0.1 § 1.4.1.2 holds a document to the XHTML 1.1 DTD, which
  has none of them, and § 2.2.1 lists none of their modules. epubcheck 5.4.0's
  grammar adds them.
- **A sound image whose file has no extension, or one epubcheck does not know,
  is PKG-022, a warning.** epubcheck 5.4.0 reports it as corrupted (PKG-021, an
  error) ([w3c/epubcheck#1793](https://github.com/w3c/epubcheck/issues/1793)).
- **A reference with a fragment to a file that is in the container but not in
  the manifest is RSC-008,** as it is without the fragment. epubcheck 5.4.0
  says RSC-007, that the file could not be found
  ([w3c/epubcheck#1794](https://github.com/w3c/epubcheck/issues/1794)).
- **EPUB 2: the `opf:role` of a `dc:contributor` is checked** as a creator's
  is (OPF-052). OPF 2.0.1 § 1.4.1.2 holds "the Dublin Core creator and
  contributor elements' OPF role attribute" to "the registered MARC Relator
  Code list" or a value that begins with `oth.`. epubcheck 5.4.0 checks only
  `dc:creator`, and its list lacks 37 codes of the present one, such as `edd`,
  which pass here.
- **EPUB 2: a `<script src>` whose file is not in the manifest is RSC-008, and
  one whose file does not exist RSC-007.** OPF 2.0.1 § 2.3: the manifest "must
  provide a list of all the files that are part of the publication", and
  scripts "are publication resources so they only have to be listed in the
  manifest"
  ([w3c/epub-specs#3147](https://github.com/w3c/epub-specs/discussions/3147));
  OCF 2.0.1 § 3.5.1 has every listed file in the container. epubcheck 5.4.0
  gives at most the usage note OPF-003.
- **EPUB 3: a `dc:date` in any full ISO 8601 form is accepted,** such as
  `20100101`, `2010-W01`, `2010-200` or `2010-01-01T10:00:00,5Z`. EPUB 3.3
  § 5.5.3.2.4: "It is RECOMMENDED that the date string conform to [iso8601-1],
  particularly the subset expressed in W3C Date and Time Formats". epubcheck
  5.4.0 gives OPF-053 for most of them. `--advisory` still names a form outside
  the subset (ADV-011).
- **NCX `playOrder` values are never an error.** One value on two targets, or
  two values on one target, is RSC-017, a warning; a gap, or no value `1`, is
  the usage note RSC-025. OPF 2.0.1 § 2.4.2: "if present, they should contain
  valid values that reflect the linear document reading order"; 2.0.1 deleted
  the sentence of OPF 2.0 that held the NCX to the other rules of Z39.86.
  epubcheck 5.4.0 reports each as RSC-005, an error.
- **EPUB 3: an element in no namespace in `META-INF/metadata.xml` is RSC-017,
  a warning.** EPUB 3.3 § 4.2.6.3.4: "they SHOULD use only namespace-qualified
  elements". In EPUB 2 it is RSC-005, an error (OCF 2.0.1 § 3.5.3: "MUST").
  epubcheck 5.4.0 checks neither.
- **A `dc:date` whose month or day has one digit, such as `2010-1-1`, is
  OPF-054 in EPUB 2, an error, and OPF-053 in EPUB 3, a warning.** So is, in
  EPUB 2, any date without a time that is not `YYYY[-MM[-DD]]`, such as `10`.
  OPF 2.0.1 § 2.2.7: "a required 4-digit year, an optional 2-digit month, and
  if the month is given, an optional 2-digit day of month"; EPUB 3.3
  § 5.5.3.2.4 recommends ISO 8601. epubcheck 5.4.0's date parser accepts them.
- **EPUB 2: a class selector whose name is no identifier, such as `.-1`, is
  CSS-008.** OPF 2.0.1 § 1.4.1.2 and OPS 2.0.1 § 1.3.7 hold a style sheet to
  CSS2, where identifiers, classes among them, "cannot start with a hyphen or
  a digit" (§ 4.1.3). epubcheck 5.4.0 accepts it. `.-a`, which CSS 2.1 allows,
  passes here too. In EPUB 3 it is the advisory ADV-012.
- **EPUB 3: more SVG references are checked for the file they name:** `url()`
  in `filter`, `mask`, `marker-start`, `marker-mid`, `marker-end` and
  `cursor`, or before a fallback such as `fill="url(a.svg#p) red"`, and the
  `href` of `textPath`, `linearGradient`, `radialGradient`, `pattern` and
  `feImage`. RSC-007 when it is missing, RSC-008 when it is not in the
  manifest, RSC-006 when it is remote. EPUB 3.3 § 4.2.5: every relative URL
  must be "equal to the content URL of an existing file in the OCF abstract
  container"; § 5.6.1: "the manifest MUST list all publication resources";
  § 3.6: "EPUB creators MUST store all other resources within the EPUB
  container". epubcheck 5.4.0 reads none of them.
- **EPUB 2 content documents are held to OPS 2.0.1's restrictions beyond
  XHTML 1.1:** a `noscript` before every `script` (§ 2.3.7), a `style` type
  other than `text/css` or `text/x-oeb1-css` (§ 2.3.8), `align="char"`
  (§ 2.3.9), and SVG animation, `script` and event attributes (§ 2.5.1) are
  RSC-005, and an `object` type that names another media type than the
  manifest is OPF-013 as an error (§ 2.3.6). epubcheck 5.4.0 accepts the
  first four and gives OPF-013 as a warning
  ([w3c/epubcheck#1780](https://github.com/w3c/epubcheck/issues/1780)).
- **UTF-16 draws no finding in an EPUB 2 book.** OCF 2.0.1 § 1.3: "All XML
  files MUST be encoded in UTF-8 or UTF-16", and OPF 2.0.1 § 1.4.1.1 and
  OPS 2.0.1 § 1.4.1.2 say it again. epubcheck 5.4.0 grades encoding without
  the version, so a UTF-16 XHTML document is HTM-058 there and any other
  UTF-16 XML file RSC-027. The same holds for a stylesheet with a byte order
  mark (OPS 2.0.1 § 1.4.1.5), which epubcheck 5.4.0 gives CSS-003
  ([w3c/epubcheck#1772](https://github.com/w3c/epubcheck/issues/1772)).
- **The navigation document's labels are read as EPUB 3.3 § 7.3 gives them.**
  "The child a or span element MUST provide a non-zero-length text label after
  concatenation of all child content": an `alt` counts at any depth, the
  element's own `title` counts where it holds embedded content, and an empty
  `span` within a labelled link is no label. `epub:type` is a list of tokens
  (§ C.2), so `toc backmatter` is a toc. An empty heading is RSC-017 within a
  `nav`, a warning, and nothing elsewhere: no clause asks it for text.
  `hidden="until-found"` passes (HTML § 6.1). epubcheck 5.4.0 reports RSC-005
  for each.
- **Roles are held to ARIA in HTML § 4 and ARIA 1.2.** `role` takes a list of
  tokens (ARIA 1.2 § 8.1); a state the element itself gives need not be
  repeated, such as `aria-checked` for `<input type="checkbox"
  role="switch"/>` (§ 5.2.2); and the roles of the table that epubcheck's
  grammar lacks are allowed: `image` on `img`, `iframe`, `object` and `embed`,
  `meter` on `img` and `meter`, `caption` on `caption`, `listbox` on
  `datalist`, `document` on `html`, `math` on `math`. `generic` ("SHOULD NOT
  be used") and the deprecated `directory` are RSC-017, warnings. epubcheck
  5.4.0 reports RSC-005 for each.
- **HTML shapes epubcheck 5.4.0's grammar lacks pass:** `menu` in an `a`, and
  an `a` without `href` in a `button` (HTML § 3.2.5.2.7 counts neither as
  interactive content); `style` as the first child where flow content is
  expected (§ 4.2.6); `base` with `target` (§ 4.2.3); `itemprop` on a `time`
  without `datetime` (§ 5.2.4); and phrasing content in `mi`, `mo`, `mn`, `ms`
  and `mtext` (§ 4.8.15). epubcheck reports RSC-005 for each.
- **Three more content rules of HTML are RSC-005 in EPUB 3.** An element with
  `tabindex` in an `a` or a `button` ("descendant with the tabindex attribute
  specified"); in a `label`, a form control other than the one it labels
  ("no descendant labelable elements unless it is the element's labeled
  control"); and a `base` with neither `href` nor `target` ("must have either
  an href attribute, a target attribute, or both"). EPUB 3.3 § 6.1.2 holds a
  document to HTML's conformance criteria. epubcheck 5.4.0 accepts the first
  two, and rejects such a `base`.
- **An `annotation-xml` may name any format in `encoding`,** unless it holds
  Content MathML, for which EPUB 3.3 § 6.1.4.1 gives two values. MathML 3
  § 5.1 closes no list; epubcheck 5.4.0 reports RSC-005 for all but a few.
- **The IDPF profiles are read as their specifications have them.** EPUB
  Dictionaries § 2.5.1.4.1 lists eight values of `dictionary-type`, not three.
  In EPUB Indexes, `body` may carry another type beside `index` (§ 2.2.1), a
  term may hold its locator and lists of locators may nest (§ 2.2.4), and an
  entry may itself be the term (§ 2.2.3). A preview or index collection may
  link to an SVG content document (Previews § 3.4, Indexes § 2.3.2.2).
  epubcheck 5.4.0 reports an error for each.
- **An `@import` after a style rule names no resource.** CSS Cascade 5 makes
  it invalid and CSS Syntax 3 drops it, so EPUB 3.3 § 4.2.5 has no URL to
  check: a missing target is not RSC-007 (ADV-021 still says the rule is
  ignored). epubcheck 5.4.0 reports RSC-007
  ([w3c/epubcheck#1787](https://github.com/w3c/epubcheck/issues/1787)).
- **An overlaid content document with no CSS passes** when the package
  declares `media:active-class`. EPUB 3.3 § 9.3.4's "must" is lowercase,
  which § 1.5 does not read as a requirement; `--advisory` reports it as
  ADV-026. epubcheck 5.4.0 reports CSS-030
  ([w3c/epubcheck#1788](https://github.com/w3c/epubcheck/issues/1788);
  [w3c/epub-specs#3125](https://github.com/w3c/epub-specs/issues/3125)).
- **A fixed-layout viewport `width` or `height` of `0` is HTM-057.** EPUB
  3.3 § 8.2.2.6: each "MUST have as its value a positive number [css2]".
  epubcheck 5.4.0's pattern accepts zero
  ([w3c/epubcheck#1762](https://github.com/w3c/epubcheck/issues/1762)).
- **Viewport values `+1200` and `.5` pass.** § 8.2.2.6 cites CSS 2's
  `<number>`, which allows a sign and a leading dot (CSS 2 § 4.3.1);
  epubcheck 5.4.0 reports HTM-057 for both
  ([w3c/epubcheck#1762](https://github.com/w3c/epubcheck/issues/1762)).
- **A viewport property with no value, followed by a space, passes**
  (`initial-scale 1, width=1200, height=600`). EPUB 3.3 appendix F's
  grammar reads it as two properties without values, which the appendix
  allows; epubcheck 5.4.0 reports HTM-047
  ([w3c/epubcheck#1763](https://github.com/w3c/epubcheck/issues/1763)).
- **An `@charset` label is read as CSS Syntax 3 § 3.2 reads it.** A label
  the Encoding Standard does not know (`x-unknown`) leaves the sheet in the
  referring document's encoding or UTF-8, an alias of UTF-8 (`utf8`,
  `unicode-1-1-utf-8`) names UTF-8, and the UTF-16 family (`utf-16`,
  `unicode`, `ucs-2`) becomes UTF-8. A declaration in single quotes or
  with two spaces is no declaration. All of these pass EPUB 3.3 § 6.3.1.2.
  epubcheck 5.4.0 reports CSS-004 for each, and CSS-003 with CSS-008 for
  `"utf-16"` ([w3c/epubcheck#1770](https://github.com/w3c/epubcheck/issues/1770)).
- **SPEC-001 (error): `encryption.xml` declares encrypted a file that must
  never be.** That is `mimetype`, the six `META-INF` files, or a package
  document: EPUB 3.3 § 4.2.6.3.2.1, OCF 2.0.1 § 3.5.2. epubcheck 5.4.0 does
  not check the list. `SPEC-*` is epubveri's family for a specification rule
  epubcheck has no id for; it is an ordinary finding, not an advisory.
- **SPEC-009 (error): the text of an EPUB 2 file is not in Unicode Normalization
  Form C.** OPS 2.0.1 § 1.3.6 and OPF 2.0.1 § 1.3.4: "it is required that Unicode
  Normalization Form C (NFC) be used". The text and attribute values of XHTML, SVG
  and the package document are read as written, so `e&#x301;` passes; comments, CSS
  and the NCX are not read. One finding per file. epubcheck 5.4.0 has no check.
- **EPUB 3: a host the URL Standard does not let an author write is RSC-020.**
  EPUB 3.3 § 4.2.5: a URL string "MUST be" a valid one. URL Standard § 3.4 and
  § 4.3, with UTS #46 § 4.1 and § 4.2, allow only letters, digits and hyphens of
  ASCII in a host name (not `w,w.example.com`), no hyphen first, last, or both
  third and fourth in a label, no dot at the end, no host that ends in a number
  and is no IPv4 address (`1.2.3.999`), and no user name
  (`http://user@example.org/`). Browsers open most such links. epubcheck 5.4.0 accepts
  them all, and in EPUB 2 so does epubveri. An underscore passes in both versions:
  the text forbids it, but the URL Standard's editor says the definition should
  allow it ([whatwg/url#245](https://github.com/whatwg/url/issues/245), open).
- **RSC-020 on a host with an encoded control character** (`http://a%01b.org/`).
  URL Standard § 3.1 forbids it in a domain; epubcheck 5.4.0 reports only a null,
  a tab and a line break. The length of a label with `ß` is counted with the `ß`
  (§ 3.3, "Transitional_Processing set to false"); epubcheck counts `ss`.
- **EPUB 3: a CSS parse error is CSS-008 at usage.** EPUB 3.3 `sec-css-req`
  asks for no `direction`, no `unicode-bidi` and UTF-8 or UTF-16, and nothing
  about parsing, so a sheet CSS Syntax recovers from passes. A nested style
  rule is CSS Nesting and draws nothing. A `<bad-url-token>` refers to nothing
  (CSS Syntax § 4.3.6), so it draws no RSC-007 or RSC-020. epubcheck 5.4.0
  reports CSS-008, RSC-007 and RSC-020 as errors
  ([w3c/epubcheck#1768](https://github.com/w3c/epubcheck/issues/1768)).
- **A comment right after a selector is fine in CSS,** in both versions:
  `.a/* note */ { }`. CSS 2 § 4.1.1 allows comments "anywhere outside other
  tokens", and CSS Syntax § 4.3.2 drops them. epubcheck 5.4.0 reports CSS-008.
- **EPUB 2: a declaration with no value is CSS-008 only where CSS 2 asks for
  one:** in a style rule, `@media`, `@page`, `@font-face` and a `style`
  attribute (OPS 2.0.1 § 3.0, CSS 2 § 4.1.8). CSS 2 does not know `@supports`,
  `@keyframes` or a margin box such as `@bottom-center`, and its core grammar
  (§ 4.1.1) takes any tokens inside them. epubcheck 5.4.0 reports CSS-008
  there too, and on the margin box itself.
- **EPUB 2: what CSS2 does not have is CSS-008, an error,** in a manifest
  style sheet and in `<style>`. OPF 2.0.1 § 1.4.1.2 holds a `text/css` file to
  its media type, OPS 2.0.1 § 1.3.7 makes that "CSS 2.0", and CSS2 § 3.1 says
  a valid style sheet follows Appendix D's grammar and holds "only at-rules,
  property names, and property values defined in this specification". So
  `@namespace`, `@supports`, `hyphens`, `-webkit-hyphens`, `white-space:
  pre-wrap`, `margin: 0.5em` in `@page` (§ 13.2.1), `p ~ p` and `p::before`
  are errors in EPUB 2; `:last-child` and `#1abc` are not, since the grammar
  takes any name there. The 2003 errata's Known Errors are applied, not its
  sentence making CSS 2.1 the errata. OPS's own additions stay valid
  (§ 1.3.5, § 3.3): `display: oeb-page-head`, `display: oeb-page-foot` and
  `oeb-column-number`. Not in a `style` attribute, which no clause gives a CSS
  level, nor in a `<style type="text/x-oeb1-css">`, which is OEBPS 1.2's. The rule keys are `css.css2.*`
  ([`src/css2.rs`](src/css2.rs)); one finding per fact per file. epubcheck
  5.4.0 accepts them all.
- **CSS-001 only on a `direction` or `unicode-bidi` the parsed sheet keeps.**
  EPUB 3.3 § 6.3.1.2, as read when w3c/epub-specs#3115 closed: the property
  is forbidden when the parsed style sheet holds it, `style` attributes
  included. A declaration CSS drops never gets there: an invalid value, a
  selector that does not parse or uses an undeclared prefix, an unknown
  at-rule, `@supports foo`, or a descriptor `@font-face` does not have. A
  false `@supports` or `@media` condition drops nothing, and `@page` keeps
  `direction` (css-page-3 Appendix A). styloria decides what is kept.
  epubcheck 5.4.0 reports CSS-001 on dropped declarations too
  ([w3c/epubcheck#1781](https://github.com/w3c/epubcheck/issues/1781)).
- **`OriginalLength="0"` is an RSC-005 error in EPUB 3.** EPUB 3.3
  `sec-enc-compression` says its "Value is a positive integer"; epubcheck
  5.4.0 accepts zero
  ([w3c/epubcheck#1782](https://github.com/w3c/epubcheck/issues/1782)).
- **An `itemprop` on an element that is no item's property is RSC-005 in
  EPUB 3.** HTML § 5.2.5: "A document must not contain any elements that have
  an itemprop attribute that would not be found to be a property of any of
  the items in that document". epubcheck 5.4.0 is silent, and its own
  `microdata-valid.xhtml` fixture has five such elements
  ([w3c/epubcheck#1775](https://github.com/w3c/epubcheck/issues/1775)).
- **An XML file read as UTF-8 whose bytes are not UTF-8 is RSC-028,** in
  both versions: one with no byte order mark and no encoding declaration, or
  one that has a UTF-8 BOM or declares `UTF-8`. XML 1.0 § 4.3.3: "it is a
  fatal error … for an entity which begins with neither a Byte Order Mark nor
  an encoding declaration to use an encoding other than UTF-8"; EPUB 3.3
  `sec-xml-constraints` and OCF 2.0.1 § 1.3 require UTF-8 or UTF-16.
  epubcheck 5.4.0 decodes the bytes leniently and reports nothing
  ([w3c/epubcheck#1784](https://github.com/w3c/epubcheck/issues/1784)).
- **An EPUB 3 `option` is held to the content model its attributes choose,**
  and `selectedcontent` and a `select`'s `button` to their places. HTML
  (form-elements): with `label` and `value` an `option` holds nothing; with
  `label` alone, or inside a `datalist`, text; otherwise no interactive
  content, `datalist`, `object` or `tabindex` descendant. `selectedcontent`
  belongs inside the `button` that is a `select`'s first child, once; that
  `button` only in a drop-down box; `legend` first in an `optgroup`. A
  `required` `select` that shows one row must begin with a placeholder
  `option`, and a `datalist` holds phrasing content or `option`s, not both.
  epubcheck 5.4.0's grammar admits all of these and nothing else checks
  them; epubveri reports RSC-005
  ([w3c/epubcheck#1785](https://github.com/w3c/epubcheck/issues/1785)).
- **EPUB 3 form controls follow HTML 4.10, in both directions.** epubcheck 5.4.0
  takes lower-case keywords only and `#rrggbb` alone for a color `input`,
  rejects a `value` such as `2026-W05` on `type="week"` or `2026-01-05T10:00` on
  `type="datetime-local"`, and does not know `switch`. HTML matches keywords in
  any letter case and allows the rest, and so does epubveri. epubveri also
  reports RSC-005 for what HTML forbids and epubcheck does not check: attributes
  that do not apply to an `input`'s `type`, impossible dates, e-mail and URL
  values, `min`/`max` and `minlength`/`maxlength` that contradict, `meter` and
  `progress` outside their range (`max` is 1 unless given), `autocomplete` and
  `accept` values, and missing `src`, `value` or `label`.
- **Other EPUB 3 attributes follow HTML too, in both directions.** epubcheck 5.4.0
  rejects these, which HTML allows: upper-case keywords in `loading`, `popover`,
  `inputmode` and a dozen more; `abbr` on `th`; `referrerpolicy` on `area`;
  `customelementregistry`; most `sandbox` keywords, and several at once unless in
  one fixed order; `datetime` values such as `4h 18m 3s`, `Z` and years past 9999;
  and `sizes` on a `link` whose `rel` is `shortcut icon`, `apple-touch-icon` or
  `ICON`. epubveri also reports RSC-005 for what HTML forbids and epubcheck does not check: dates that do not exist, a `time` whose
  text is no date and which has no `datetime`, `colspan` above 1000 and `rowspan`
  above 65534, a `+` before a number, `accesskey` tokens longer than one
  character, `target=""`, the attributes a kind of `script` or `link` does not
  take, a `rect` `area` without `coords`, a subtitles `track` without `srclang`,
  two open `details` of one name, `media` on a `meta` other than `theme-color`, and
  a `link` in the body whose `rel` is not "body-ok" (4.2.4). It reads the syntax of
  `srcset`, `sizes`, `media`, `allow` and `is`, so a `data:` URL with line breaks is
  an error in `srcset`, which ends a URL at a space. It reports a second `autofocus`
  in one scope (6.6.7), and asks nothing of the markup inside a `template`, whose
  contents "have no conformance requirements" (4.12.3).
- **EPUB 2 follows OCF 2.0.1 on file names and rootfiles.** § 3.3 does not
  forbid `|`, controls or private use, and lets two names differ only by
  normalization; § 3.5.1 says only one package rootfile SHOULD be included,
  so a second is a PKG-013 warning. epubcheck 5.4.0 applies EPUB 3.3's rules
  ([w3c/epubcheck#1771](https://github.com/w3c/epubcheck/issues/1771)).
- **EPUB 3: `dir` is matched as HTML matches an enumerated attribute,** ASCII
  case-insensitive and unpadded (HTML § 2.3.3), and `<bdo dir="auto">` is
  RSC-005 (§ 4.5.25). So `dir=" rtl"` is RSC-005 too. epubcheck 5.4.0
  accepts both ([w3c/epubcheck#1769](https://github.com/w3c/epubcheck/issues/1769)).
- **EPUB 3: a `<script type="module">` is scripted content.** EPUB 3.3
  § 6.3.2.1 excludes only data blocks, and HTML 4.12.1 does not make a module
  script one, so it needs the `scripted` property (OPF-014 without it, no
  OPF-015 with it). epubcheck 5.4.0 asks only for a JavaScript media type, so
  it reports OPF-015 on the declared case and nothing on the other
  ([w3c/epubcheck#1773](https://github.com/w3c/epubcheck/issues/1773)).
- **An RDFa `prefix` with more than one space after the colon passes**
  (`dc:  http://…`). RDFa Core 1.1 § 5 gives `NCName ':' ' '+ xsd:anyURI`;
  epubcheck 5.4.0's pattern asks for exactly one space and reports RSC-005
  ([w3c/epubcheck#1776](https://github.com/w3c/epubcheck/issues/1776)).
- **EPUB 3: `itemtype` or `itemref` without `itemscope`, and `itemid` without
  both, are RSC-005.** HTML § 5.2.2 has a "must not" for each, and EPUB 3.3
  § 6.1.2 holds XHTML content documents to HTML's conformance criteria.
  epubcheck 5.4.0 is silent ([w3c/epubcheck#1775](https://github.com/w3c/epubcheck/issues/1775)).
- **SPEC-004 and SPEC-005: "version needed to extract" other than 10, 20 or
  45 in a local file header, and a file name over 255 bytes.** EPUB 3.3
  §§ 4.3.2 and 4.2.3, OCF 2.0.1 §§ 4 and 3.3. epubcheck 5.4.0 checks neither
  ([w3c/epubcheck#1777](https://github.com/w3c/epubcheck/issues/1777),
  [w3c/epubcheck#1779](https://github.com/w3c/epubcheck/issues/1779)).
- **EPUB 2: `container version` must be `1.0`,** and `META-INF/manifest.xml`,
  `metadata.xml` and `rights.xml` follow OCF 2.0.1 §§ 3.5.1–3.5.6 (ODF manifest
  root, namespace-qualified elements, well-formed). epubcheck 5.4.0 takes any
  `version` at EPUB 2 and does not check these rules for the other three
  ([w3c/epubcheck#1777](https://github.com/w3c/epubcheck/issues/1777)).
- **EPUB 3: a prefix mapped to `http://idpf.org/epub/vocab/structure/#` is
  OPF-007b,** as one mapped to the `www` spelling already was. EPUB 3.4
  § 7.4.3.2 gives this URL for the Structural Semantics Vocabulary, and
  § 5.3.4 forbids mapping a prefix to a default vocabulary. epubcheck 5.4.0
  checks only the `www` spelling.
- **More than one `pageBreakSource` is RSC-005.** EPUB 3.4 § D.2.9:
  "Cardinality: zero or one". epubcheck 5.4.0 does not count them.
- **SPEC-006: the manifest lists the `mimetype` file** (EPUB 3.3 § 4.2.2,
  "MUST NOT be listed in the manifest"). epubcheck 5.4.0 gives only USAGE
  OPF-097 ([w3c/epubcheck#1779](https://github.com/w3c/epubcheck/issues/1779)).
- **SPEC-007 and SPEC-008: bit 3 set with no data descriptor, and a central
  directory header that points at no local file header** (ZIP application
  note §§ 4.3.9.1 and 4.3.2, through EPUB 3.3 § 4.3.2 and OCF 2.0.1 § 4).
  epubcheck 5.4.0 reads both books as valid
  ([w3c/epubcheck#1779](https://github.com/w3c/epubcheck/issues/1779)).
- **EPUB 3: one `media:duration` per publication and per overlay, and
  `media:active-class` is a class name, not a selector** (D.8.2 with D.2;
  § 9.3.4). epubcheck 5.4.0 checks neither ([w3c/epubcheck#1778](https://github.com/w3c/epubcheck/issues/1778)).
- **SPEC-010 to SPEC-016: seven EPUB 2 sentences** — an XML island item
  without `required-namespace` (OPF 2.0.1 § 2.3.1.2), an XHTML `ops:case`
  using an Extended Module without `required-modules` (OPS 2.0.1
  § 2.6.3.1.2.2), a CSS2 `@font-face` descriptor outside OPS's six (§ 3.4),
  inline SVG or `ops:switch` in DTBook (§§ 2.5.1, 1.4.1.1), a second `.opf`
  file (OPF 2.0.1 § 1.4.1.2), a guide `type` neither listed nor `other.`
  (§ 2.6), and an NCX with no meta carrying the unique identifier (§ 2.4.2;
  epubcheck's own minimal EPUB 2 fixtures lack it). epubcheck 5.4.0 checks
  none of them.
- **EPUB 2: an XML island with `fallback-style` and no `fallback` passes.**
  OPF 2.0.1 § 2.3.1.2 allows either; epubcheck 5.4.0 reports OPF-043.
- **EPUB 3: `alternate-script` in the language of the property it refines,
  and a `srcset` width that is not the image's natural width, are RSC-005**
  (EPUB 3.3 sec-alternate-script; HTML 4.8.4.2.1). epubcheck 5.4.0 checks
  neither.
- **SPEC-017 (EPUB 2): a tour `site` must refer to an OPS Content Document
  in the manifest** (OPF 2.0.1 § 2.5). **EPUB 3: a container `link` href
  must be path-relative, an `alternate` link must not carry `refines`, and a
  manifest resource of an XML-based type must be well-formed** (EPUB 3.3
  `sec-container.xml-link-elem`, `sec-alternate`, `sec-xml-constraints`).
  epubcheck 5.4.0 checks none of these.
- **EPUB 3: a `refines` must be path-relative and reference a file in the
  container, with no more `..` than its folder is deep, and an element there if
  it has an id as its fragment** (EPUB 3.3 `attrdef-refines` and § 4.2.5).
  epubcheck 5.4.0 checks only the `#id` form and a value with a scheme, and
  reports `#epubcfi(…)`, which names a place without an id.
- **A `url()` in the `style` attribute of an SVG element is a reference**
  (EPUB 3.3 § 3.6, `sec-manifest-elem`): RSC-007, RSC-008, RSC-006.
  epubcheck 5.4.0 reads `style` attributes on HTML elements only.
- **EPUB 2: a `pageList` with an `id` and no `class`, or a `class` and no `id`,
  passes.** OPF 2.0.1 § 2.4.1.2 holds the NCX to its DTD, which declares both as
  `#IMPLIED`, each on its own; epubcheck 5.4.0 reports RSC-005.
- **EPUB 2: `&nbsp;` and the other XHTML entities pass under an XHTML 1.0
  DOCTYPE,** whose DTD declares them, as they do under XHTML 1.1. epubcheck
  5.4.0 gives the fatal RSC-016 and then RSC-012 for links into that file.
- **A remote stylesheet does not draw OPF-018.** EPUB 3.3 D.6.4's
  "remote-resources" describes it; epubcheck 5.4.0 says the declared
  property is not needed.

## What it declines to do

- **It never writes to a book.**
  [epubsana](https://github.com/veripublica/epubsana) does repairs.
- **The library takes no unpacked directories,** nor does the npm package:
  their input is the packaged file. The command line takes one with `-i <DIR>`,
  as epubcheck does with `-mode exp`.
- **It does not validate DTBook,** so OPF-021, which fires only inside DTBook
  content, will never be implemented. That is the one gap in
  `docs/COVERAGE.md`. SPEC-013 asks only whether a DTBook document holds
  inline SVG or an `ops:switch`, which OPS forbids there.
- **It adds no OEBPS 1.2 support** beyond what exists.
- **It reads no network and no other file.** Any such access is a security
  defect (`SECURITY.md`).
- **It has no EPUB 3.x version gate.** Every EPUB 3 book declares
  `version="3.0"`, so a book cannot say which 3.x it targets. Rules follow the
  latest stable EPUB 3, as epubcheck does.

"Out of scope" never justifies inventing an error for a book we don't cover.

## CLI

```
epubveri -i <PATH> [-i <PATH> ...] [OPTIONS]
```

Positional paths are not accepted.

| Option | Meaning |
|---|---|
| `-i`, `--input <PATH>` | The input: an `.epub`, or a directory that holds one unpacked EPUB. Repeat for several; the exit code aggregates. |
| `--ignore-undeclared-files` | With a directory: leave out the files the manifest does not list. Off by default; with an `.epub` it is a usage error. |
| `--format human\|json\|ids` | Report format; `human` is the default. |
| `--profile dict\|edupub\|idx\|preview` | Also check against an extension profile. |
| `-v`, `--epub-version 2\|2.0\|3\|3.0` | Validate as this version. On a disagreement PKG-001 reports it and the requested version wins, as in epubcheck. |
| `--sort severity\|document` | Order of the human report only; `severity` is the default. Machine formats are always in document order. |
| `-u`, `--usage` | Include usage-severity findings. Decides what every format contains, and the JSON `summary` describes the output. |
| `--advisory` | Also emit `ADV-*`. They print with or without `-u`. |
| `--accessibility` | Also report what the book lacks for accessibility, in a list of its own. Never changes the EPUB findings, the verdict or the exit code. Not with `--format ids`. |
| `--explain <RULE>` | Say why a rule exists, with its clause and the usual repair. RULE is a message id or a `rule` key. Reads no book and takes no other option; an id with no explanation yet is exit 2. |
| `-V`, `--version` | Print the version and exit 0. |
| `-h`, `--help` | Print help and exit 0. |

| Exit code | Meaning |
|---|---|
| 0 | Every input is valid: no error or fatal findings. |
| 1 | Every input was processed; at least one has errors. |
| 2 | A usage error, or an input that could not be processed. |

A readable but broken file gets a verdict and exit 1, even if it is not a ZIP.
A missing file exits 2 with a full envelope holding a PKG-018 fatal. An input
that cannot be read, or a directory that is no unpacked EPUB, exits 2 with
`status: "error"` and the reason in `inputs[].error`. Only a wrong
command line leaves stdout empty, so parse stdout first and fall back to stderr.
epubcheck has no exit code 2.

**A directory** is read as the package it would be: the same checks run, and
the files stay on disk. What only a ZIP can get wrong (the order and compression
of `mimetype`, SPEC-004, SPEC-007) cannot be found there, so check the packed
book before you publish it. `.git`, `.DS_Store`, `Thumbs.db` and the like are
left out; any other name is the book's, a hidden one too. A symbolic link, and
a directory with neither `mimetype` nor `META-INF`, are exit code 2.
With `--ignore-undeclared-files`, files that no manifest lists are left out as
well, symbolic links included, and the human report says how many. So a
`node_modules` beside the book draws nothing. What the book uses and does not
list is RSC-008 all the same, `META-INF` is always checked, and a link the
manifest does list is still exit code 2.

## Output

**Parse `--format json`, never the human report.** The envelope is specified in
[FORMATS.md](https://github.com/veripublica/conventions/blob/main/FORMATS.md),
and `convention` names the version of that spec. `docs/INTEGRATING.md` has the
full contract, how to present findings, a worked example, and how to choose and
verify a release archive.

Each item has `type`, `code`, `severity`, `message`, and when known `rule`,
`location`, `position` (1-based line and column) and `data`. `data` can hold:

| Field | Meaning |
|---|---|
| `params` | The values interpolated into `message`, unabbreviated. |
| `element_path`, `namespaces` | An XPath-style path to the node, and its prefix bindings. |
| `violation_kind` | On schema violations, one of six kinds (`report::ViolationKind`). |
| `xml_error` | On every `*.malformed_xml` finding, which way the document is not well-formed XML (`report::XmlErrorKind`, thirteen kinds). |
| `advisory_basis` | On advisories, `spec-silent`. (`spec-ahead` is no longer emitted.) |

Severities are `fatal`, `error`, `warning`, `info` and `usage`. Only `fatal` and
`error` make a book invalid. A fatal stops reading the unit it occurs in, so
later findings in that unit are missing.

Codes use `-` or `_`: epubcheck spells some of them `HTM_061` or `MED_007`, and
epubveri mirrors that. A pattern must accept both, and a trailing letter
(`[A-Z]+[-_][0-9]+[a-z]?`, for `HTM_060a` or `RSC-007w`).

`rule` keys come from two places: the code, and the pattern ids of the
Schematron files in `schemas/`. Searching `src/` alone misses the second.

### Advisory family

`usage` severity, and it never affects the verdict or the exit code.

- **`ADV-*` (`spec-silent`):** no specification requires it, but the book is
  probably wrong. These never graduate.
  - ADV-001 to ADV-004, ADV-009 to ADV-012, ADV-014, ADV-015, ADV-017,
    ADV-019 to ADV-026.

`NEXT-*` (`spec-ahead`) is closed. Its rules are required by a specification,
so since the verdict follows the specification they report without the flag:
NEXT-016 as PKG-007 and NEXT-018 as RSC-007, RSC-008, RSC-026 or RSC-030.

`src/ids.rs` has what each one means.

### Accessibility

`--accessibility` answers another question than the EPUB check, so its results
stay out of `items`, `summary` and `status`. With `--format json` each input
that could be read has an `accessibility` object:

| Field | Meaning |
|---|---|
| `standards` | The standards the findings refer to. |
| `checked` | `false` when nothing could be checked. |
| `findings` | `code`, `rule`, `level`, `clause`, `location`, `position`, `message`, `data`. |
| `manual` | Questions for a person: `key` (stable, translate by it), `criterion`, `question`, and `places` when known. |
| `not_checked` | Files that were not checked, each with a `reason`: they could not be read, or they are in the reading order and are not XHTML. |

| Code | Fires when | Clause | `level` |
|---|---|---|---|
| A11Y-001, 002, 003 | `schema:accessMode`, `accessibilityFeature`, `accessibilityHazard` is missing | EPUB Accessibility 1.1 § 2.2 | `must` |
| A11Y-004, 005 | `schema:accessibilitySummary`, `accessModeSufficient` is missing | § 2.2 | `should` |
| A11Y-006 | a `dcterms:conformsTo` begins with "EPUB Accessibility" and does not match the pattern | § 3.5.2 | `must` |
| A11Y-007 | there is such a claim and no `a11y:certifiedBy` | § 3.5.3.1 | `must` |
| A11Y-008 | two values the schema.org vocabulary says must not be set together | vocabulary §§ 4.2, 5.2 | `vocabulary` |
| A11Y-009 | an EPUB 3 book has page break markers and no page list | § 3.4.1.3.2 | `must` |
| A11Y-010 | the page list leaves out page break markers, once per book with the count | § 3.4.1.3.2 | `must` |
| A11Y-101 | an `img`, a linked `area` or an image button has no text alternative | WCAG 2.1, 1.1.1 (F65) | `A` |
| A11Y-102 | an XHTML content document has no title, or an empty one | WCAG 2.1, 2.4.2 | `A` |
| A11Y-103 | text whose language nothing states, once per document | WCAG 2.1, 3.1.1 | `A` |

- **No finding does not mean accessible.** Most of WCAG needs a person. Do not
  show an empty list as a pass.
- **What is not certain is a question.** An image with no `alt` that CSS may
  hide, or that only a `figcaption` describes, is in `manual` with its place.
- A page break marker is `epub:type="pagebreak"` or `role="doc-pagebreak"`. A
  marker the page list does not name, but whose place it links (the start of the
  document, an anchor beside it), is in `manual`. EPUB 2 has no markup for a
  marker, so it gets neither finding.
- Metadata counts in the form the book's version uses: `meta property` in
  EPUB 3, `meta name` in EPUB 2. The message says when only the other form is
  there.
- An empty `aria-label` or `title`, or one of spaces only, gives no name (Accessible
  Name Computation 1.2), although F65 asks only whether the attribute is there.
- An `aria-labelledby` counts only if it names an element of the document. An
  `alt` counts as text for A11Y-103.
- Criteria 1.1.1, 2.4.2 and 3.1.1 read the same in WCAG 2.0, 2.1 and 2.2.
- EPUB Accessibility 1.2 is a draft and swaps the levels of A11Y-001 and
  A11Y-005. Ace by DAISY already follows it, so the two tools differ there.

## Library

Pin the minor version: before 1.0, breaking changes land as `0.x.0`, marked
"Breaking" in `CHANGELOG.md`. MSRV is in `Cargo.toml` (`rust-version`).

- `validate_bytes`, `validate_bytes_with_profile`, `validate_bytes_with_options`
  return a `report::Report`.
- `validate_path`, `validate_path_with_profile`, `validate_path_with_options` do
  the same from a path and return `io::Result<Report>`.
- `Options` has `profile`, `epub_version` and `advisory`. The default matches
  `validate_bytes`.
- `accessibility::check_bytes` and `check_path` take the same `Options`, use
  only `epub_version`, and return an `accessibility::Accessibility`, never a
  `Report`.
- `PROFILES` lists the profile names.
- `Report` has `messages`, `is_valid()`, `errors()`, `fatals()`, `warnings()`,
  `infos()`, `usages()` and `render_human()`.
- `Message` has `id`, `severity`, `text`, `location`, `position`, `rule`,
  `params`, `element_path`, `violation_kind`, `xml_error` and `render_human()`.
- `check_style_text(css, label, &options)` reports what validation would say
  about that CSS in an inline `<style>`, except where its urls lead.
  `style_text_urls(css)` lists the urls. A test keeps these equal to the
  validator's answers.

Other tools in the family call these directly. Do not rename them or change
their meaning without telling the consumers:

- `xmlguard::check`, the scan run before each XML parse, and its `MAX_*`
  constants;
- `xmlext::is_xml_blank`;
- `htm::declare_dtd_entities`, `htm::DtdShift` and `htm::xhtml_entity`;
- `encoding::sniff`, `encoding::Sniffed` and `encoding::parser_accepts`.

The `rule`, `location`, `params`, `violation_kind` and `xml_error` fields are
part of the same contract. Positions and wording are not.

## WebAssembly

`epubveri-wasm/` holds the bindings and publishes `@veripublica/epubveri-wasm`.
It adds no validation logic. `validate(bytes, profile?, advisory?, epubVersion?)`
returns one envelope `inputs[i]` object, `check_accessibility(bytes, epubVersion?)`
the `accessibility` object, and `version()` the version.
Its `README.md` has the API.

It differs from the CLI in two ways:

- PKG-016 is not reported, because the check is about the file name and the
  function receives only bytes.
- `data.namespaces` is a `Map`, not a plain object.

`epubveri-wasm/src/lib.rs` has a test that counts the advisories listed in that
README. A new advisory has to be listed there too.

## Limits

| Limit | Value | Where |
|---|---|---|
| One inflated container entry | 64 MiB; past it, LIM-001 | `ocf::MAX_ENTRY_BYTES` |
| Bytes inflated for one book | 256 MiB; past it, LIM-002 | `ocf::MAX_BOOK_BYTES` |
| XML nesting depth | 256 | `xmlguard::MAX_XML_DEPTH` |
| Bytes added by entity expansion | 64 MiB | `xmlguard::MAX_EXPANSION_BYTES` |
| Attributes on one element | 256 | `xmlguard::MAX_ATTRIBUTES` |
| Elements in one document | 1,000,000 | `xmlguard::MAX_ELEMENTS` |

Each constant's doc comment gives the measurement behind it. The largest values
seen on real books are well below these limits. A panic, an abort or resource
use out of proportion to the input counts as a security problem (`SECURITY.md`).

## Measurements

**epubcheck's own test suite,** epubveri 0.63.0 against epubcheck 5.4.0, 1086
scenarios (each run prints what it skips, and why):

| | |
|---|---|
| Should-error cases flagged | 540 of 547 |
| Exact message ID | 683 of 686 |
| False positives on should-be-clean cases | 14 of 369 |
| Wrong severity | 6 of 723 |

Every miss and every gap above is a deliberate difference listed under "Known
differences from epubcheck": a CSS parse error is CSS-008 at usage in EPUB 3
(four misses, five severities), a second package document in EPUB 2 is a PKG-013
warning (one miss, one severity), and CSS-030 is the advisory ADV-026 (three misses,
the three IDs). Eleven of the clean cases are minimal EPUB 2 books whose NCX
carries no meta with the unique identifier, which OPF 2.0.1 § 2.4.2 requires
(SPEC-016). The other three hold markup HTML forbids, such as `<bdo dir="auto">`
and subtitles with no `srclang`, an `itemprop` that belongs to no item, and a `data:`
URL with line breaks in `srcset`. These fixtures are synthetic and say
nothing about real books. One scenario is a partial hit: epubcheck adds CHK-008
there, announcing a failure of its own checker
([w3c/epubcheck#1735](https://github.com/w3c/epubcheck/issues/1735)).

**Real books,** epubveri 0.54.0 against epubcheck 5.4.0, 574 books on a private shelf, compared by
message ID with `-u`:

- 496 books report exactly the same set of IDs.
- 49 of the other 78 are EPUB 3 books whose `nav` carries `aria-label` or
  `aria-labelledby`, which epubcheck 5.4.0 rejects
  ([w3c/epubcheck#1726](https://github.com/w3c/epubcheck/issues/1726), closed
  upstream). epubveri accepts it.
- 28 report an ID epubveri alone has, each from a rule epubcheck lacks: SPEC-009 in
  12 EPUB 2 books, SPEC-002 in 8, RSC-005 for `target` in 6, and RSC-005 for an EPUB 3
  `img` without `alt` in 2. epubcheck accepts 9 of the 28 (4 with SPEC-009, 3 with
  `target`, 2 with `img`) and rejects the others on other grounds.
- The last one is a deliberate difference about entity handling, in a document
  epubcheck stops reading.
- Where both report an ID a different number of times (223 cases), epubveri's
  count is the lower, except in four books where the surplus is exactly those `img`
  and `target` errors.

**Coverage,** per message ID against epubcheck 5.4.0: 216 of 218 live checks, 213
in full and 3 in part. `docs/COVERAGE.md` is generated, so regenerate it rather
than editing it.

**Speed,** epubveri 0.54.0 against epubcheck 5.4.0 on one machine
(`docs/BENCHMARK.md`, with the method): a median book took 0.026 s against 2.00 s,
and the shelf 21.4 s against about 20 minutes. Each release is also checked by
`--bin speed` against the previous one.

## Repository layout

| Path | What it holds |
|---|---|
| `src/lib.rs`, `src/main.rs` | The public entry points; the thin CLI. |
| `src/ids.rs` | Every message ID. **The authority on what the build emits.** |
| `src/report.rs`, `src/envelope.rs` | Findings; the JSON envelope. |
| `src/ocf.rs`, `src/filename.rs`, `src/encoding.rs` | The container, file names, encoding detection. |
| `src/opf.rs` | The package document and whole-book cross-references. |
| `src/htm.rs`, `src/forms.rs`, `src/attrs.rs`, `src/attr_values.rs`, `src/svg.rs`, `src/mathml.rs`, `src/css.rs`, `src/navdoc.rs`, `src/ncx.rs`, `src/url.rs`, `src/image.rs`, `src/cmt.rs`, `src/foreign.rs`, `src/ssv.rs`, `src/aria_roles.rs` | Content and resources. CSS goes through the sibling crate [styloria](https://github.com/veripublica/styloria). |
| `src/smil.rs`, `src/edupub.rs`, `src/dict.rs`, `src/indexes.rs`, `src/previews.rs`, `src/layout.rs`, `src/regionnav.rs`, `src/renditions.rs` | Extensions. |
| `src/rng/`, `src/schematron/`, `src/xpath/` | Our RELAX NG and Schematron engines, and the XPath they use. |
| `src/xmlguard.rs`, `src/xmlext.rs`, `src/xmlname.rs` | The pre-parse guard; XML helpers. |
| `schemas/` | The grammars, embedded at compile time by `build.rs`. |
| `epubveri-wasm/` | The WebAssembly bindings and the demo page. |
| `harness/` | Measurement tools (`epubveri-harness`, not published). |
| `scripts/preflight.sh` | The release pre-flight. |
| `LICENSE-THIRD-PARTY.txt` | Generated by `--bin notices`; the copy in `epubveri-wasm/` goes into the npm package. |
| `docs/` | `USAGE.md` (for people), `INTEGRATING.md` (for tool authors), `ARCHITECTURE.md` (the pipeline), `BENCHMARK.md`, `COVERAGE.md`. |

`corpus/` is gitignored and holds third-party material. Test fixtures are never
committed here.

## Build and test

```sh
cargo build --release
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo build -p epubveri-wasm --target wasm32-unknown-unknown --locked
scripts/preflight.sh            # everything above and the instruments; SKIP_SLOW=1 skips the slow ones
```

On Windows, Rust needs Microsoft's linker, from Build Tools for Visual Studio
(*Desktop development with C++*). Without it every build, `cargo install epubveri`
included, stops with ``linker `link.exe` not found``. VS Code does not provide it.

`cargo fmt --check` is enforced in CI. After changing a schema, rebuild with
`cargo build --release --workspace`. The grammars are embedded at compile time,
so a stale harness binary reports the old schema's findings.

To use a local styloria, add an uncommitted override and check that `Cargo.lock`
no longer names the registry for it, because a patch can be silently ignored:

```toml
[patch.crates-io]
styloria = { path = "../styloria" }
```

## Measuring

Each tool runs as `cargo run --release -p epubveri-harness --bin <name>`. Each
answers a different question, so do not read one as a general result.

| `--bin` | Question | Needs |
|---|---|---|
| `corpus` | Do we report what epubcheck's own fixtures expect? | `corpus/epubcheck` |
| `compare` | Where do we and epubcheck disagree on these books? | a JVM, the jar; `-- <paths>` |
| `coverage` | Regenerates `docs/COVERAGE.md`. | `corpus/epubcheck` |
| `severities` | Does each ID carry epubcheck's severity? | `corpus/epubcheck` |
| `versions` | Which IDs are EPUB 2 or EPUB 3 only, by their call sites? | `corpus/epubcheck` |
| `downgrade` | Prepares EPUB 3 books re-declared as EPUB 2, for `compare`. | input books |
| `epubtests` | What do we say about W3C's conformance publications? | `corpus/epub-tests` |
| `hostile` | Does adversarial input abort, panic or time out? | nothing |
| `fuzz` | Does a mutated valid book panic? | nothing |
| `speed` | Per book, is this build slower than the previous release? | the release binary |
| `spike` | A quick self-contained sanity check. | nothing |
| `notices` | Regenerates `LICENSE-THIRD-PARTY.txt` from what the packages link. `--check` compares. | nothing |

```sh
git clone --branch v5.4.0 --depth 1 https://github.com/w3c/epubcheck corpus/epubcheck
git clone --depth 1 https://github.com/w3c/epub-tests corpus/epub-tests
```

`compare` looks for the jar at `corpus/tools/epubcheck-5.4.0/epubcheck.jar` and
for Java under Homebrew's OpenJDK path. Override them with `EPUBCHECK_JAR` and
`EPUBCHECK_JAVA`. Run epubcheck with `-u`, or the two tools are not comparing the
same output.

A "no change" result needs evidence that both sides ran. Compare per book, not
by total: one bad book can hide a regression of many findings.

Before implementing a row from `docs/COVERAGE.md`, read epubcheck's call site in
its source, and ask what runs before it.

## Contributing and licence

Pull requests are welcome under AGPL-3.0-only (`CONTRIBUTING.md`); contributors
keep their copyright and sign nothing. Issues are welcome too, and a false
positive is the report the project most wants.

`AGPL-3.0-only` (`LICENSE`, `LICENSING.md`). Until 0.55.0 epubveri was also
offered under a commercial licence; that offer has ended.
`LICENSE-THIRD-PARTY.txt` holds the licences of the crates compiled into the
binaries and the npm package. After any dependency change, regenerate it with
`--bin notices`; the pre-flight fails if it is stale.

"epubcheck" is W3C's name. Do not reuse or imitate it in a product name, label or
caption, and write our own message wording.
