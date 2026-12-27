# epubveri — architecture and internals

This document is for people who want to understand (or work on) the
codebase itself: how validation actually flows through the code, what
each module is responsible for, how the custom schema engines work, and
how to test and measure the project. If you just want to *use* epubveri,
see the main [`README.md`](../README.md) instead.

Options, API, limits and measurements are in [`AGENTS.md`](../AGENTS.md).
This document is a map of *what exists*. For what changed between releases,
and why, see [`CHANGELOG.md`](../CHANGELOG.md).

## The validation pipeline, in order

Feeding a `.epub` file into epubveri walks through the following layers,
each one only reached if the layer before it didn't already fail
outright:

1. **Is it a real ZIP file at all?** (`src/ocf.rs`) — corrupted archives,
   truncated files, or files that are secretly some other format
   entirely (e.g. a JPEG someone renamed to `.epub`) are caught here,
   with a real byte-signature sniff (`src/image.rs`) used to give a more
   specific "this is corrupted" vs. "this is actually a JPEG" message.
2. **OCF container rules** (`src/ocf.rs`) — the `mimetype` entry's exact
   required shape (present, first, uncompressed, no extra ZIP metadata),
   `META-INF/container.xml` pointing at the real package document,
   `META-INF/encryption.xml` and `signatures.xml` if present, file-name
   conformance for every entry in the archive (`src/filename.rs`).
3. **The package document (OPF)** (`src/opf.rs`, by far the largest
   module) — this is where most cross-referencing happens, since it's
   the one place with a view of the *whole* book: metadata completeness,
   manifest/spine integrity, declared media-types vs. actual file
   content, the EPUB 3 navigation document requirement, and dispatching
   into every other check that needs whole-book context (which content
   documents reference which resources, which extension specs are in
   play, and so on).
4. **Content documents** — the actual XHTML chapter files, plus embedded
   SVG and MathML, each validated against their own content model
   (`src/rng` for XHTML's grammar, `src/svg.rs`, `src/mathml.rs`), plus a
   long tail of narrower checks (`src/htm.rs`, `src/navdoc.rs`,
   `src/ncx.rs`, `src/layout.rs`, `src/url.rs`, `src/css.rs` via the
   sibling `styloria` crate).
5. **Optional extension specifications**, each triggered only when a
   book actually declares it's using that feature: Media Overlays
   (`src/smil.rs`), EDUPUB (`src/edupub.rs`), Dictionaries & Glossaries
   (`src/dict.rs`), Indexes (`src/indexes.rs`), Previews
   (`src/previews.rs`), Region-Based Navigation (`src/regionnav.rs`),
   Multiple Renditions (`src/renditions.rs`).

Every finding, from every layer, accumulates into one flat
[`Report`](../src/report.rs) — a list of `Message`s, each with an
epubcheck-compatible ID (e.g. `RSC-005`), a severity (`Fatal` / `Error` /
`Warning` / `Info` / `Usage`), a human-readable message, and an optional location. There's
no early-exit-on-first-error; a single validation run collects
everything it can find.

## Workspace layout

This repository is a **Cargo workspace** with three members:

- **`epubveri`** (root `Cargo.toml`, `src/`) — the actual product: the
  library (`lib.rs`, used as a dependency by other Rust projects) and
  the thin CLI binary (`main.rs`). This is the crate published to
  crates.io, so its own dependency list is kept deliberately minimal (only
  what the validator itself needs at runtime: `zip`, `flate2`, `roxmltree`,
  `unicode-normalization`, `serde`, `serde_json`, and the sibling `styloria`
  CSS-parser crate).
- **`harness/`** (`epubveri-harness` crate) — a development-only tool
  that measures epubveri's real-world accuracy against epubcheck's own
  test suite (see "Testing and measurement" below). It depends on
  `epubveri` via a plain path dependency (`epubveri = { path = ".." }`),
  plus `regex` and `zip` for its own purposes. It lives in a separate
  workspace member specifically so a dev-only dependency like `regex`
  never has to appear in the *published* crate's own `Cargo.toml` — a
  library consumer pulling in `epubveri` from crates.io should never see
  `regex` in their dependency tree at all.
- **`epubveri-wasm/`** (`epubveri-wasm` crate) — the WebAssembly delivery
  of the validator: a `cdylib` that exposes a single `validate(bytes,
  profile)` function over `epubveri`'s existing public API, so the whole
  validator runs in the browser with no JVM and no server. It's a separate
  member for the same reason `harness/` is — to keep its JS-boundary
  dependencies (`wasm-bindgen`, `tsify`) out of the core
  crate's manifest. It adds no validation logic of its own. See "The
  WASM boundary" below.

There's also a small standalone binary, **`spike`**, in the harness
(`harness/src/spike.rs`). It used to live in the core crate as
`src/bin/spike.rs`, where Cargo's auto-discovery made it a second binary of
the published package; the core crate now sets `autobins = false`, so the
CLI is the only thing `cargo install epubveri` installs. See "Testing and
measurement" for what it does.

### Behaviour-bearing dependencies: epubveri is the family anchor

A few of epubveri's dependencies don't merely *support* the validator — they
*are* its behaviour. EPUB is a ZIP container, so the `zip` crate's tolerance for
slightly-malformed archives directly decides which files epubveri can read at
all; the same goes for the XML parser (`roxmltree`) and encoding handling. Across
the veripublica family — epubveri, epubsana, and (in time) epublift all embed the
`epubveri` crate — these must not diverge: if two tools linked two different
*majors* of `zip`, the same borderline archive could be readable to one and a
fatal "not a ZIP" to the next — a user-visible incompatibility no spec rule
catches, and two copies of `zip` compiled into one binary.

So the practice: **the family tracks epubveri's major version for these
behaviour-bearing dependencies** (`zip`, the XML parser, encoding); Cargo's
semver unification handles the rest. And the corollary for epubveri as the
anchor — **a major bump of a behaviour-bearing dependency is never routine**: it
can move the fatal-verdict line (what counts as "not a ZIP"), so it earns its own
release-note line, a run of the edge-case corpus, and the expectation that
epubsana/epublift follow in their next releases.

## Module reference

### Container & package layer

- **`ocf.rs`** — the OCF (Open Container Format) layer: opening the ZIP,
  the `mimetype` rules, locating the package document via
  `META-INF/container.xml`, `encryption.xml`/`signatures.xml`. Also
  home to `parse_xml`, the shared `roxmltree`-based XML parsing helper
  every other module uses (handles `DOCTYPE`-bearing documents, which
  `roxmltree` rejects by default as an extra security precaution, and
  runs every text through `xmlguard::check` first). And it holds the two
  resource limits on reading the container: one entry may inflate to
  64 MiB (`LIM-001` past it) and one publication to 256 MiB across its
  entries (`LIM-002`). Neither is a silent skip: a resource refused is
  named in the report.
- **`unpacked.rs`** — the command line's `-i <DIR>`: an unpacked book as a ZIP
  archive that exists nowhere. Its headers are made in memory and the files'
  contents are read from disk, so every check runs on it unchanged. With
  `--ignore-undeclared-files` it leaves out what no manifest lists and keeps
  the names (`Ocf::skipped`), so a used file is undeclared and not missing.
- **`opf.rs`** — the package document: metadata, manifest, spine,
  declared media-types, the navigation-document requirement, broken
  internal references. This is the largest file in the project by a
  wide margin, because it's the only module with a full view of the
  book (every other content-document-level check gets called *from*
  here, once per content document, with the manifest/spine context
  those checks need to resolve cross-references).
- **`filename.rs`** — OCF file-name conformance (forbidden characters,
  trailing full stops, non-ASCII usage) and case-fold/Unicode-
  normalization duplicate-name detection.
- **`image.rs`** — byte-level magic-number sniffing for the raster Core
  Media Types (JPEG/PNG/GIF/WebP), used to cross-check a declared
  media-type against what a file's bytes actually are.
- **`cmt.rs`** — the EPUB 3 Core Media Types list (§3.2), shared by
  several checks that need to know "is this a type EPUB natively
  supports, or a foreign one that needs a fallback."
- **`foreign.rs`** — the foreign-resource/fallback rules (§3.3/§3.5): a
  non-Core-Media-Type resource needs a working fallback chain, with
  several real, narrow exemptions (`video/*`, `<link>`/`<track>`
  targets, `<picture>`'s own stricter rule).

### Schema engines

Two general-purpose validation engines were built from scratch for this
project, because the checks epubcheck itself expresses via RelaxNG and
Schematron needed *some* real engine behind them, and a from-scratch,
narrowly-scoped implementation was more maintainable than a full spec
implementation would have been.

- **`rng/`** — a pure-Rust, derivative-based RELAX NG validation engine
  (implementing the algorithm from James Clark's "An algorithm for
  RELAX NG validation"). See `rng/pattern.rs` (the pattern data model,
  with hash-consing — every structurally-identical `Pattern` is
  interned so `Rc::ptr_eq` becomes a reliable identity check; this
  turned out to be load-bearing, not just an optimization — without it,
  ordinary flowing prose triggers exponential blowup after ~15-20
  sibling elements), `rng/derive.rs` (the derivative algorithm itself,
  with its per-event derivatives memoized on those interned patterns:
  elements of one kind reach the same pattern, so after the first one an
  element's attributes and its parent's next step are looked up rather
  than rebuilt, which made attribute-heavy content ~15x faster),
  `rng/load.rs` (parses the RELAX NG *XML* syntax into the in-memory
  grammar), `rng/datatype.rs` (XSD datatype lexical validation). Used
  to validate the package document against `schemas/package.rng` and
  content documents against `schemas/xhtml.rng`.
- **`xpath/`** + **`schematron/`** — a real (if deliberately scoped-down)
  XPath 1.0 engine and a Schematron rule executor built on top of it.
  `xpath/lexer.rs` → `xpath/parser.rs` (recursive-descent, standard
  XPath 1.0 precedence) → `xpath/eval.rs` (the evaluator — see its own
  doc comment for a genuine XPath gotcha it gets right: an unprefixed
  name in a node-test means the *null* namespace, never "whatever the
  document's default namespace is"). Deliberately excludes
  `matches()`/`tokenize()` (would need a regex engine) and
  `resolve-uri()`. `schematron/mod.rs` loads and runs
  `<pattern>`/`<rule>`/`<assert>`/`<report>` documents against it — see
  its own doc comment for why Schematron's `context` attribute needs a
  genuinely different resolution strategy (a backwards-walking "match
  pattern" check) than an ordinary forward XPath query.

Both engines were split into their own standalone repositories at one
point (`styloria` for a related CSS parser, `schemora` for the
XPath/Schematron engine) under the theory that they're general-purpose
and might be useful to other projects. `styloria` earned that split — it
has a real, active dependency relationship with epubveri. `schemora`
didn't: epubveri never actually switched to depending on it, so it sat
as an orphaned fork with no real user, and was archived; the XPath/
Schematron code you see in `xpath/`/`schematron/` here is the one true
canonical copy going forward. The lesson: only
split code into its own repo for a *real, concrete* second consumer, not
a theoretical one.

### Content-document checks

- **`htm.rs`** — XML declaration / DOCTYPE / entity / encoding checks,
  plus a handful of attribute- and element-level checks that don't fit
  neatly elsewhere. Includes small hand-written raw-text scanners for
  things `roxmltree` has no structured API for at all (the XML
  declaration's version, DOCTYPE-declared entities, a document's
  original byte-level encoding).
- **`svg.rs`** — SVG content-model checks: `foreignObject` (reuses the
  XHTML RELAX NG grammar via a wrap-and-reparse trick — no separate SVG
  content model needed for that one case), `title` (a much more
  permissive content model, confirmed via real fixtures), a generic
  element-vocabulary check, `epub:type` placement rules, id validity/
  uniqueness, and SVG link accessibility.
- **`mathml.rs`** — MathML content-model checks (Presentation vs.
  Content MathML, the `annotation-xml` encoding-equivalence rules).
- **`navdoc.rs`** — the EPUB 3 navigation document's own content model
  (the `toc`/`page-list`/`landmarks` nav types and their differing
  content rules).
- **`ncx.rs`** — the EPUB 2 NCX (legacy table-of-contents) format.
- **`layout.rs`** — fixed-layout-specific checks: the `<meta
  name="viewport">` mini-grammar and the SVG `viewBox` requirement.
- **`url.rs`** — a small hand-written URL syntax validator (schemes and
  characters). **`host.rs`** has the rules for the host and port.
- **`css.rs`** — CSS checks, built on the sibling `styloria` crate:
  its parser, its decoder (a stylesheet's bytes become text in CSS
  Syntax 3's order: byte order mark, `@charset`, then UTF-8), its
  reference scans (every `url()` and every class or type name a
  selector holds) and its validation of properties and descriptors.
  epubveri decides what to report: malformed declarations, empty
  `@font-face` rules, `url()` resource resolution, encoding checks.
  Where styloria reaches further than epubcheck reads (a `url()` inside
  another function, a class name inside `:not()`), what a specification
  requires is reported anyway: a nested `url()`'s target is checked
  like any other.

### Optional extension specifications

Each of these is triggered by a book actually declaring it uses the
corresponding feature (typically via `dc:type`, a manifest `properties`
value, or a `<collection>` element) — a book that doesn't use a feature
never touches the corresponding module at all.

- **`smil.rs`** — Media Overlays (synchronized text/audio playback).
  Deliberately scoped to the actual EPUB Media Overlays profile of
  SMIL, not general SMIL 3.0 (which has ~40-50 elements across a dozen
  modules epubveri has no reason to support).
- **`edupub.rs`** — the EDUPUB profile (educational publications):
  teacher's editions, accessibility metadata requirements, HTML5
  microdata usage.
- **`dict.rs`** — EPUB Dictionaries & Glossaries: dictionary entry
  content models, Search Key Map documents.
- **`indexes.rs`** — EPUB Indexes: index content models and collection
  structure.
- **`previews.rs`** — EPUB Previews: preview-publication identification
  and preview collections.
- **`regionnav.rs`** — Region-Based Navigation (an accessibility-
  oriented navigation extension).
- **`renditions.rs`** — Multiple-Rendition Publications (one book
  packaged as several renditions — e.g. reflowable + fixed-layout —
  selected via `container.xml`).

### Support

- **`envelope.rs`** — the machine-readable JSON envelope (`--format
  json`), which is a published contract rather than an output format:
  the WASM bindings return the same per-input shape, and epubsana
  consumes it. `docs/INTEGRATING.md` documents it field by field.
- **`xmlguard.rs`** — the limits a text must meet before it is handed to
  `roxmltree`, checked by a scan of the raw bytes: nesting depth (the
  tree walks recurse, and a stack overflow aborts the process), entity
  expansion, attributes on one element (the parser's duplicate check is
  quadratic) and elements in one document (memory is spent per element).
  Public, because a program that parses EPUB content itself needs the
  same guard for its own parse; epubsana calls it. The scan has to read
  the text the way the parser does, or a document can hide from it, so
  where it cannot place a byte it keeps counting.
- **`xmlext.rs`** — the small extension trait that pins down
  *namespace-less* attribute access, because `roxmltree`'s bare-`&str`
  lookup matches by local name and so also matches `xml:lang` for
  `lang`. Also holds XML's own whitespace predicate, which is four
  characters and not Unicode's class.
- **`report.rs`** — the `Report`/`Message`/`Severity` types every check
  writes into. Deliberately simple: a flat `Vec<Message>`, no early
  termination.
- **`ids.rs`** — every message ID this project emits, as named
  constants, each with a one-line comment describing the condition.
  Reconciled against epubcheck's own real message bundle so that IDs
  match exactly where checks overlap — but message *wording* is always
  our own, never copied.

## The WASM boundary

`epubveri-wasm/src/lib.rs` is deliberately tiny. It does exactly one thing:
call `epubveri::validate_bytes_with_options` with the caller's profile,
advisory flag and EPUB version, and re-shape the resulting `report::Report`
into the machine envelope's `inputs[i]` object (`Report`, `Summary`, `Item`,
`Position`, `Data`, all `#[derive(Serialize, Tsify)]`), minus the CLI-only
`path` and `error`. A JS caller reads the same object the CLI's
`--format json` emits per input. The core `&'static str` message IDs and the
`Severity` enum are flattened to strings there; nothing else changes.

Using `tsify` (the result crosses as `tsify::Ts<Report>`) rather than a bare
`serde-wasm-bindgen` conversion is what gives JS/TS consumers a **real
generated `.d.ts`** — `validate(bytes: Uint8Array, profile?: string | null,
advisory?: boolean | null, epub_version?: string | null): Report` with fully
typed interfaces — instead of an untyped `any`. `wasm-pack build --target web` emits an ES module plus the
wasm binary into `epubveri-wasm/pkg/` (git-ignored); `epubveri-wasm/demo/`
consumes it directly.

One check is intentionally unreachable from WASM: `PKG-016` (the `.epub`
file *extension* should be lowercase) is filename-based and lives in
`lib.rs::validate_path`, not `validate_bytes` — the WASM entry point only
ever sees bytes, never a filename. Everything else is identical to the
native library, verified by cross-checking `validate()` against the CLI:
**every real book on the shelf produced identical message IDs and verdicts**
when this was last run (PKG-016 excluded on both sides).

The check is worth re-running after anything that touches the WASM boundary
— the serialization types, the `Report`/`Item` shapes, or the entry point's
argument list. Build the same crate for Node (`wasm-pack build epubveri-wasm
--target nodejs`), then for each book call `validate(bytes, null, null,
null)` and compare the finding codes and `status` against `epubveri -u -i
<book> --format json`. Note that the CLI wraps its report in `inputs[0]`, while
the WASM call returns that object directly. **The `-u` is not optional**: the
CLI hides usage-severity findings by default and the WASM call returns every
finding, so without it about half the books differ by their usage lines alone
while every status still agrees.

**Check the comparison is not vacuous before believing it.** Most of the
books on a clean shelf produce no findings at all, and two empty lists
compare equal — the same failure this project has hit before. The run above
compared **54,514 findings across the 364 books that produced at least one**.

## The `schemas/` directory

`schemas/package.rng`, `schemas/xhtml.rng` and `schemas/ops-switch.rng`
(RELAX NG grammars) and `schemas/package.sch` (Schematron rules) are all
**authored from scratch for this project** — not derived from, or copied out of,
epubcheck's or W3C's own schema files. This is a deliberate provenance
decision: it keeps the codebase's provenance clean under its licence
(see [`LICENSING.md`](../LICENSING.md)),
and it also means these schemas are *not* a mechanical translation of
epubcheck's — they were built and tuned directly against real corpus
test fixtures (see "Testing and measurement" below), which is also why
they lean permissive in places a stricter schema wouldn't (favoring
"don't false-positive on a valid real-world book" over "reject anything
even slightly unusual").

`schemas/ops-switch.rng` is the one grammar that is not a content model. An
EPUB 2 `ops:switch` (OPS 2.0.1 § 2.6.3) is checked against it, and then the
switch is unwrapped: its `default`'s children are validated against
`xhtml.rng` in its place (`rng::Grammar::ops_switch`). § 2.6.3.1.3 defines
validity that way, as a rewrite of the document, and RELAX NG cannot say it.

## Testing and measurement

There are three distinct layers, answering three different questions:

1. **`cargo test`** — ordinary Rust unit
   tests scattered across the modules above, each testing one specific
   function or rule in isolation with a small hand-built input. Answers
   "does this one piece of logic do what I think it does."
2. **`cargo run --release -p epubveri-harness --bin spike`** — builds ~25 small, synthetic,
   deliberately-broken EPUB files (one per high-value structural check,
   e.g. "manifest references a file that doesn't exist"), validates
   each one in-process, and reports whether epubveri caught the
   specific problem each fixture was built to expose. Answers "do the
   core mechanisms work at all," as a fast sanity check — it doesn't
   need epubcheck's real corpus (see below) to run, so it's the
   quickest thing to run after a change.
3. **`cargo run --release -p epubveri-harness --bin corpus`** (the
   harness is a separate workspace member, so it needs naming; `cd
   harness && cargo run --release --bin corpus` does the same) —
   the real accuracy measurement. epubcheck ships its own test suite as
   Cucumber `.feature` files, each describing one specific test book
   and the exact error/warning it's supposed to produce (or that it
   should be completely clean). This tool parses those `.feature`
   files, builds (or wraps) the corresponding EPUB fixture, runs it
   through epubveri, and reports three numbers: what fraction of "this
   should error" cases got the *exact same message ID* epubcheck itself
   would report, what fraction of "this should be clean" cases stayed
   clean (no false alarms), and — for the scenarios that expect an error
   *and* assert "no other errors or warnings" — what fraction we
   over-reported on. All broken down by message-ID family (`RSC-`,
   `OPF-`, `HTM-`, ...). The first is the headline number quoted in
   [`AGENTS.md`](../AGENTS.md).

   **Know what these numbers cannot see** (issue #26; four rules were
   found wrong in one week without any of them moving). Recall asks
   whether the expected id was reported, never whether something else was
   too — that is what the third number is for, and it was added late. But
   even that only covers warning-and-above, because that is all
   epubcheck's fixtures assert the absence of: **nothing in this corpus
   scores a spurious *usage*-level finding**, and no amount of harness
   strictness changes that. Nor can it score a rule for which epubcheck
   defines a message but writes no scenario (`OPF-097`), or a document
   shape it simply has no fixture of (the EPUB 2 DTD-entity documents in
   #23). For those classes the honest instruments are invariant tests over
   our own rule tables (see `ssv.rs`) and real books.

   epubcheck's own test corpus isn't redistributed in this
   repository — it's a separate project under a separate license. It's
   expected to be cloned locally into a gitignored `corpus/` directory
   (`corpus/epubcheck/`) before running this tool; the harness will
   tell you if it can't find it.

   Since epubveri only ever validates a *complete* EPUB (a real ZIP
   container), but many of epubcheck's own test fixtures are bare,
   single-file test cases (a lone `.opf`, or a lone `.xhtml` content
   document, exercising epubcheck's own single-file check modes), the
   harness's `wrap.rs` module synthesizes a minimal, otherwise-valid
   book around each bare fixture so it can still be validated as a real
   book. This wrapping is itself a documented source of a few narrow,
   understood scoring exclusions (see `harness/src/corpus.rs`'s own doc
   comments) — a handful of message IDs that are real, correct findings
   on the *synthetic wrapper* rather than the fixture under test, and
   are excluded from scoring for that reason alone.

Beyond those three, each harness binary answers one question the others
cannot, and treating any of them as general is the recurring mistake:
`hostile` generates EPUBs built to break the validator (abort, panic,
timeout, a guard that stopped refusing, a guard that refuses honest input);
`fuzz` mutates real books and fails on any panic; `compare` runs epubcheck
itself over the same books and diffs the findings by ID, the only instrument
that sees a disagreement; `epubtests` runs W3C's own conformance
publications; `coverage` regenerates [`COVERAGE.md`](COVERAGE.md) from both
tools' sources. Real books are checked per book against a saved baseline,
never by shelf total, because one pathological book carries enough findings
to hide a regression. `scripts/preflight.sh` runs all of it before a
release.

### A worked example: adding a new check

If you want to see how a check actually gets built in this project, the
pattern is always the same:

1. **Find the real rule.** Read the relevant section of the EPUB
   specification, and — critically — find the corresponding real test
   fixtures in epubcheck's own corpus (both the fixture that should
   trigger the error, *and* at least one fixture that's valid despite
   looking superficially similar). Never guess a rule from the spec
   text alone; the corpus's actual fixtures repeatedly turn out to
   encode narrower or subtly different rules than a first reading of
   the spec would suggest.
2. **Implement it** in the most specific module for the concern (a new
   function in an existing file, or a new file if it's a genuinely new
   area — see the module reference above for precedent).
3. **Verify against the corpus.** Run the `harness`'s corpus tool,
   scoped to the relevant feature file if useful, and confirm the
   target scenario is now hit *and* that no previously-passing "should
   stay clean" fixture regressed (a new check can absolutely introduce
   a false positive on unrelated, previously-fine content — this has
   happened repeatedly and is exactly what this step catches).
4. **Add a unit test** for the specific function, independent of the
   corpus.
5. Only once all of that is green: consider it done, and move on.
