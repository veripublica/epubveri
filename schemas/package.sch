<?xml version="1.0" encoding="UTF-8"?>
<!--
  epubveri — EPUB package-document Schematron rules.

  Authored from scratch for epubveri (copyright the project owner; ships
  under the project's AGPL-3.0-only license). NOT derived from
  epubcheck's real Schematron files, which were read only for understanding
  during this increment's design — same
  clean-room stance as schemas/package.rng and schemas/xhtml.rng.

  Evaluated with epubveri's own XPath 1.0 *core* subset engine (src/xpath/) —
  deliberately without matches()/tokenize()/resolve-uri() (regex/URI-
  resolution engines, out of scope for this increment). That means a few
  real epubcheck checks aren't reachable yet: dcterms:modified's exact
  date-format regex, and @refines-as-relative-URL. Those are left for a
  later increment once (if) the engine grows those functions.

  Covers: unique-identifier resolving to a real dc:identifier;
  dcterms:modified occurring exactly once; @refines fragment targets
  existing. (id uniqueness used to be here too — see the note below.)
-->
<schema xmlns="http://purl.oclc.org/dsdl/schematron">
  <ns uri="http://www.idpf.org/2007/opf" prefix="opf"/>
  <ns uri="http://purl.org/dc/elements/1.1/" prefix="dc"/>

  <!-- **This whole file is the EPUB 3 package schema.** epubcheck holds the
       same line in its `OPFChecker.validatorMap`, which puts `package-30.sch`
       behind `version(EPUBVersion.VERSION_3)`; its EPUB 2 package Schematron
       (`schema/20/sch/opf.sch`) has exactly two rules, id uniqueness and the
       duplicate `guide` reference, and both of ours live in Rust
       (`check_duplicate_ids`, `check_guide_duplicates`).

       So `crate::opf::check` runs this schema only when `is_epub3`. Before
       that gate existed, 40 of these patterns fired on any EPUB 2 package
       that happened to carry an `@property`, `@refines`, `<collection>` or
       package `<link>` - constructs EPUB 2 does not have, where epubcheck
       reports the grammar error and asks nothing further. Measured three
       ways, one book each: a bad `rendition:layout` value, a dangling
       `@refines`, and a `role` refining nothing all drew findings from us and
       none from epubcheck.

       **`opf-identifier-not-empty` was the exception and is why this was not
       a blanket edit.** `dc:identifier` is an EPUB 2 element too and
       epubcheck reports an empty one in *both* versions, so that rule moved
       to Rust (`check_identifier_not_empty`) rather than going silent with
       the rest. Any future rule that applies to both versions has to go the
       same way, or into a second schema.

       The `starts-with(, '3')` predicates left in some rules below
       are now redundant. They are kept rather than rewritten because the
       rewrite is churn with no behavioural gain and every context is a chance
       to change a rule by accident. -->

  <!-- id uniqueness ("duplicate id ...", RSC-005) is NOT here: it lives in
       `check_duplicate_ids` in src/opf.rs, and this note exists so that
       reading this file does not leave you thinking the rule was forgotten.

       It was expressed here as
         <let name="id-set" value="//*[@id]"/>
         <rule context="*[@id]">
           <assert test="count($id-set[normalize-space(@id)
                                       = normalize-space(current()/@id)]) = 1"/>
       which is quadratic: each element carrying an id rescans every other
       one. On a 4,000-item package document that single rule was 11.5s of a
       15.5s validation. XPath 1.0 has no way to say "unique" in less than
       quadratic time, so it moved to Rust rather than being rewritten — one
       hash pass. The Rust reports byte-identically (one finding per
       occurrence, normalized id in the text, no rule slug), which is what
       keeps the corpus a real check on it.

       This is the exception, not a precedent: a rule belongs in this file
       unless it is provably not expressible here at acceptable cost.

       `$id-set` went with it: that rule was its only user, and it was this
       schema's only schema-level `let`. -->

  <!-- EPUB 3 only, same reasoning (and the same fix) as opf-date-cardinality
       below: epubcheck's package schema is where this rule lives, and that
       schema is only applied to EPUB 3 packages. An EPUB 2 package whose
       unique-identifier resolves to nothing draws epubcheck's hand-coded
       OPF-030 and no schema error - we were adding an RSC-005 saying the
       same thing in worse words (issue #26). Our own OPF-030 check covers
       both versions, so nothing is lost. -->
  <pattern id="opf-unique-identifier">
    <rule context="opf:package[starts-with(@version,'3')][@unique-identifier]">
      <assert
        test="/opf:package/opf:metadata/dc:identifier[normalize-space(@id) = normalize-space(current()/@unique-identifier)]"
        >package unique-identifier "<value-of select="normalize-space(@unique-identifier)"/>" does not
        resolve to a dc:identifier element</assert>
    </rule>
  </pattern>

  <!-- dcterms:modified is an EPUB 3 requirement only; EPUB 2 packages don't
       have (or need) it, so this is scoped to version="3.*" packages. Only the
       publication's own counts: EPUB 3.3 sec-metadata-last-modified lets more
       modified properties stand when "they require a refines attribute"
       (epub-test-books `modified-refines-item`; epubcheck's `package-30.sch`
       has the same `not(@refines)`). -->
  <pattern id="opf-dcterms-modified-count">
    <rule context="opf:package[starts-with(@version, '3')]/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'dcterms:modified'][not(@refines)]) = 1"
        >package metadata must have exactly one dcterms:modified meta element</assert>
    </rule>
  </pattern>

  <pattern id="opf-refines-target-exists">
    <!-- An EPUB CFI is a fragment of the package document too, and names a
         place without an id (epub-test-books #1091). -->
    <rule context="*[@refines][starts-with(normalize-space(@refines), '#')][not(starts-with(normalize-space(@refines), '#epubcfi('))]">
      <let name="refines-target" value="substring(normalize-space(@refines), 2)"/>
      <assert test="//*[normalize-space(@id) = $refines-target]"
        >@refines target "<value-of select="$refines-target"/>" does not exist</assert>
    </rule>
  </pattern>

  <!-- Doitsu, MobileRead #163. Seven "must refine a X property" assertions,
       ported from epubcheck's `package-30.sch` patterns `opf.meta.title-type`,
       `authority`, `term`, `identifier-type`, `role`, `collection-type` and
       `source-of`.

       The reported case is `refines="title"` where `refines="#title"` was
       meant. The tests compare `@refines` against `concat('#', @id)`, so a
       missing `#` fails them - which is how epubcheck turns a malformed
       reference into a *specific* error about what the property must refine,
       and why it reports an ERROR where we only had a warning. That is a
       verdict difference, not a wording one: the book was INVALID to epubcheck
       and VALID to us.

       Two of epubcheck's tests use an XPath 2.0 parenthesised union
       (`../(dc:identifier|dc:source)[...]`), rewritten here as a union of two
       full paths, which is the XPath 1.0 spelling of the same thing. -->

  <pattern id="opf-meta-title-type-refines">
    <rule context="opf:meta[normalize-space(@property)='title-type']">
      <assert test="exists(../dc:title[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)])"
        >property "title-type" must refine a "title" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-authority-refines">
    <rule context="opf:meta[normalize-space(@property)='authority']">
      <assert test="exists(../dc:subject[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)])"
        >property "authority" must refine a "subject" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-term-refines">
    <rule context="opf:meta[normalize-space(@property)='term']">
      <assert test="exists(../dc:subject[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)])"
        >property "term" must refine a "subject" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-identifier-type-refines">
    <rule context="opf:meta[normalize-space(@property)='identifier-type']">
      <assert test="exists(../dc:identifier[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)] | ../dc:source[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)])"
        >property "identifier-type" must refine an "identifier" or "source" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-role-refines">
    <rule context="opf:meta[normalize-space(@property)='role']">
      <assert test="exists(../dc:creator[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)] | ../dc:contributor[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)] | ../dc:publisher[concat('#',normalize-space(@id)) = normalize-space(current()/@refines)])"
        >property "role" must refine a "creator", "contributor", or "publisher" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-collection-type-refines">
    <rule context="opf:meta[normalize-space(@property)='collection-type']">
      <assert test="exists(../opf:meta[normalize-space(@id)=substring(normalize-space(current()/@refines),2)][normalize-space(@property)='belongs-to-collection'])"
        >property "collection-type" must refine a "belongs-to-collection" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-meta-source-of-refines">
    <rule context="opf:meta[normalize-space(@property)='source-of']">
      <assert test="exists(@refines) and exists(../dc:source[normalize-space(@id)=substring(normalize-space(current()/@refines),2)])"
        >the "source-of" property must refine a "source" property</assert>
    </rule>
  </pattern>

  <pattern id="opf-refines-must-be-relative">
    <rule context="*[@refines]">
      <assert test="not(contains(@refines, '://'))"
        >@refines must be a relative URL</assert>
    </rule>
  </pattern>

  <!-- "should use a fragment identifier" is a warning with its own code
       (RSC-017), not RSC-005 - the schematron::run() call site in opf.rs
       maps every finding to RSC-005/Error uniformly, so this is
       hand-coded in opf.rs instead (same reason OPF-086's rendition:
       spread-portrait check is hand-coded, not Schematron). -->

  <!-- 5.4 The package element -->
  <!-- "metadata must come before manifest" needs sibling-order comparison,
       which our XPath 1.0 core doesn't support (no preceding-sibling::
       axis) - hand-coded in opf.rs instead (a plain child-index compare). -->

  <!-- 5.5.2 Metadata values -->

  <!-- EPUB 3 only, exactly like dc:title below and for the same reason.
       `package-30.rnc` types it `datatype.string.nonempty`; EPUB 2's
       `opf20.rng` gives dc:language `DC.metadata-common-content`, which
       permits an empty value - only dc:identifier there takes
       `DC.metadata-required-content`. An empty dc:language in EPUB 2 is
       OPF-055 (hand-coded in opf.rs), not RSC-005. -->
  <pattern id="opf-language-not-empty">
    <rule context="opf:package[starts-with(@version, '3')]/opf:metadata/dc:language">
      <assert test="string-length(normalize-space(.)) &gt; 0"
        >dc:language must be a string with length at least 1</assert>
    </rule>
  </pattern>

  <!-- EPUB 3 only: an empty dc:title is an error (RSC-005). EPUB 2 is
       more lenient here - a real corpus fixture expects only a warning
       (OPF-055, hand-coded in opf.rs since this schema engine reports
       every finding as RSC-005 uniformly). -->
  <pattern id="opf-title-not-empty">
    <rule context="opf:package[starts-with(@version, '3')]/opf:metadata/dc:title">
      <assert test="string-length(normalize-space(.)) &gt; 0"
        >dc:title must be a string with length at least 1</assert>
    </rule>
  </pattern>

  <!-- The `property` attribute is EPUB 3's; an EPUB 2 package document has
       no such attribute, and epubcheck's 2.0 grammar rejects it outright
       ("attribute 'property' not allowed here") without ever asking about
       its value. So every rule keyed on it is scoped to version="3.*",
       exactly as the dc:date, dc:title and dcterms:modified rules above are -
       otherwise an EPUB 2 book carrying a stray `@property` collects findings
       epubcheck does not report. Measured one book against 5.3.0. -->
  <pattern id="opf-meta-value-not-empty">
    <rule context="opf:package[starts-with(@version, '3')]//opf:meta[@property]">
      <assert test="string-length(normalize-space(.)) &gt; 0"
        >a meta element's value must be a string with length at least 1</assert>
    </rule>
  </pattern>

  <!-- 5.5.4.4 The dc:date element. "Only one dc:date" is an EPUB 3 rule; EPUB 2
       legitimately carries several dc:date elements distinguished by
       opf:event (creation, modification, publication), so this is scoped to
       version="3.*" packages - matching dcterms:modified and dc:title above. -->
  <pattern id="opf-date-cardinality">
    <rule context="opf:package[starts-with(@version, '3')]/opf:metadata[dc:date]">
      <assert test="count(dc:date) = 1"
        >element "dc:date" not allowed here (only one dc:date element is allowed)</assert>
    </rule>
  </pattern>

  <!-- 5.5.5 The meta element

       `property` and `scheme` must be one non-empty name token, and a link's
       `properties` must not be empty: the package grammar types them
       (`xsd:NMTOKEN`/`NMTOKENS`, as epubcheck's `package-30.rnc` does). Four
       patterns here imitated the empty and the list cases until 2026-10-07,
       and could not see the character case (`property="x&#160;"`). -->

  <!-- an unprefixed, unknown "scheme" value is OPF-027, not RSC-005 -
       hand-coded in opf.rs for the same reason as above. -->

  <!-- 5.5.7 The link element -->

  <!-- 5.8 Collections -->

  <pattern id="opf-collection-manifest-not-toplevel">
    <rule context="opf:package/opf:collection[normalize-space(@role) = 'manifest']">
      <assert test="false()"
        >a manifest collection must be the child of another collection</assert>
    </rule>
  </pattern>

  <!-- 5.7 Spine. An itemref whose idref names no manifest item. The Java
       side of epubcheck reports it as OPF-049 and `package-30.sch` reports it
       again as RSC-005; epubcheck gives both, and so do we (EPUB 3 only, as
       that Schematron is; compared with 5.4.0, 2026-09-25). This is the last
       of epubcheck's corpus scenarios we answered with one id of two. -->
  <pattern id="opf-itemref-resolves">
    <rule context="opf:package[starts-with(@version, '3')]/opf:spine/opf:itemref[@idref]">
      <assert test="/opf:package/opf:manifest/opf:item[normalize-space(@id) = normalize-space(current()/@idref)]"
        >the itemref's idref names no manifest item</assert>
    </rule>
  </pattern>

  <!-- 5.9.3 NCX -->

  <!-- **EPUB 3 only**, matching epubcheck's `opf.toc.ncx.2`, which lives in
       `package-30.sch` and so never runs on a 2.0 package. Unscoped, this
       doubled with the hand-coded EPUB 2 check in `opf.rs`
       (`opf.spine.missing_toc_epub2`) on `spine-toc-attribute-missing-error`:
       two findings where epubcheck gives one.

       The hand check is the one that stays, and it is not
       interchangeable with this rule — epubcheck's EPUB 2 requirement comes
       from `opf20.rng`, where `toc` is required whether or not an NCX item
       exists, while this rule needs one to be there. A 2.0 book with no NCX
       at all is reported by epubcheck and by the hand check, and would be
       reported by nothing if this rule were made to serve both. -->
  <pattern id="opf-legacy-ncx-toc-required">
    <!-- At the NCX item, one finding per NCX item, as epubcheck's
         `opf.toc.ncx.2` places it (compared with 5.4.0, 2026-09-25); it used
         to sit on the spine. -->
    <rule context="opf:package[starts-with(@version, '3')]/opf:manifest/opf:item[normalize-space(@media-type) = 'application/x-dtbncx+xml']">
      <assert test="/opf:package/opf:spine[@toc]"
        >the spine "toc" attribute must be set when an NCX document is present</assert>
    </rule>
  </pattern>

  <!-- media:active-class / media:playback-active-class name the CSS class
       a reading system applies to the currently active/playing
       media-overlay element - a single, unqualified class name, not
       refining anything else. -->
  <pattern id="media-active-class-no-refines">
    <rule context="opf:meta[normalize-space(@property) = 'media:active-class' or normalize-space(@property) = 'media:playback-active-class']">
      <assert test="not(@refines)"
        >the "<value-of select="normalize-space(@property)"/>" property must not have a refines attribute</assert>
    </rule>
  </pattern>

  <pattern id="media-active-class-single-name">
    <rule context="opf:meta[normalize-space(@property) = 'media:active-class' or normalize-space(@property) = 'media:playback-active-class']">
      <assert test="not(contains(normalize-space(.), ' '))"
        >the "<value-of select="normalize-space(@property)"/>" property must define a single class name</assert>
    </rule>
  </pattern>

  <!-- D.3 Meta properties vocabulary — refines-target-type and cardinality
       rules for the fixed set of meta[@property] values the EPUB 3
       "Meta properties vocabulary" defines. Each property refines either a
       plain Dublin Core element (checked via a namespace-qualified
       existence test, e.g. //dc:subject[@id=...] — our XPath 1.0 core has
       no local-name() function) or another meta property (checked by the
       target's own @property).

       The per-property "must refine X" asserts are NOT here: they are the
       `opf-meta-*-refines` patterns further up, ported straight from
       epubcheck. This block used to carry a second copy of all seven with a
       looser target lookup, so every one of those violations was reported
       twice; the duplicates were removed rather than the originals, because
       the looser lookup was also what made the pairing rule over-report. -->


  <!-- The authority/term pairing is ONE rule per `dc:subject`, not one per
       `meta`. epubcheck's context is `opf:metadata/dc:subject` and it makes
       three reports from there; ours were four patterns contexted on the
       `meta`, so each offending `meta` blamed itself and a subject carrying
       two `authority` properties drew two findings where epubcheck draws
       one. Same shifted-context defect as the `rendition:*` family — see
       `a_duplicated_cardinality_property_is_reported_once` in `opf.rs`.

       The two "must refine a subject" patterns stay on the `meta`: that
       question really is asked of each property, and epubcheck asks it from
       its own per-`meta` patterns too.

       `@refines` is matched with epubcheck's fixed `substring(..., 2)`, NOT
       this file's optional-'#' convention. Measured, not assumed: with the
       optional form, two authorities refining a bare `s1` counted as two
       against one subject and drew a pairing finding epubcheck does not make
       (5 findings against its 4) — the looser lookup turns a rule that only
       *counts* into a false positive. -->
  <pattern id="meta-authority-term-pairing">
    <rule context="opf:metadata/dc:subject">
      <let name="subject-id" value="normalize-space(@id)"/>
      <let name="authorities" value="//opf:meta[normalize-space(@property) = 'authority'][substring(normalize-space(@refines), 2) = $subject-id]"/>
      <let name="terms" value="//opf:meta[normalize-space(@property) = 'term'][substring(normalize-space(@refines), 2) = $subject-id]"/>
      <report test="count($authorities) = 1 and count($terms) = 0"
        >A term property must be associated with each authority property</report>
      <report test="count($authorities) = 0 and count($terms) = 1"
        >An authority property must be associated with each term property</report>
      <report test="count($authorities) &gt; 1 or count($terms) &gt; 1"
        >Only one pair of authority and term properties may be defined for the same expression</report>
    </rule>
  </pattern>



  <pattern id="meta-belongs-to-collection-refines">
    <rule context="opf:meta[normalize-space(@property) = 'belongs-to-collection'][@refines]">
      <let name="target-id" value="substring(normalize-space(@refines), 1 + starts-with(normalize-space(@refines), '#'))"/>
      <assert test="//opf:meta[normalize-space(@id) = $target-id]/@property = 'belongs-to-collection'"
        >Property "belongs-to-collection" can only refine other "belongs-to-collection" properties</assert>
    </rule>
  </pattern>


  <pattern id="meta-collection-type-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'collection-type']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'collection-type'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"collection-type" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>

  <pattern id="meta-display-seq-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'display-seq']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'display-seq'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"display-seq" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>

  <pattern id="meta-file-as-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'file-as']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'file-as'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"file-as" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>

  <pattern id="meta-group-position-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'group-position']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'group-position'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"group-position" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>


  <pattern id="meta-identifier-type-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'identifier-type']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'identifier-type'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"identifier-type" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>


  <pattern id="meta-source-of-value">
    <rule context="opf:meta[normalize-space(@property) = 'source-of']">
      <assert test="normalize-space(.) = 'pagination'"
        >The "source-of" property must have the value "pagination"</assert>
    </rule>
  </pattern>


  <pattern id="meta-source-of-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'source-of']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'source-of'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"source-of" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>


  <!-- EPUB 3.4 D.2.9: "Cardinality: zero or one", and D.1 reads that as
       "the number of times the property MAY be specified". It extends the
       publication and no other expression, so the count is the package's,
       whatever `refines` says. EPUB 3.3 does not define the property, so no
       3.3 book is held to another rule. epubcheck 5.4.0 does not check it. -->
  <pattern id="meta-page-break-source-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'pageBreakSource']) &lt;= 1"
        >the "pageBreakSource" property must not occur more than one time</assert>
    </rule>
  </pattern>


  <pattern id="meta-title-type-cardinality">
    <rule context="opf:meta[normalize-space(@property) = 'title-type']">
      <report test="preceding-sibling::opf:meta[normalize-space(@property) = 'title-type'][normalize-space(@refines) = normalize-space(current()/@refines)]"
        >"title-type" cannot be declared more than once to refine the same expression</report>
    </rule>
  </pattern>

  <!-- D.4 Metadata link vocabulary -->

  <pattern id="link-record-no-refines">
    <rule context="opf:link[contains(concat(' ', normalize-space(@rel), ' '), ' record ')]">
      <assert test="not(@refines)"
        >a "record" link must not have a "refines" attribute</assert>
    </rule>
  </pattern>

  <!-- EPUB 3.3 sec-alternate: "MUST NOT be used when the refines attribute
       is present". Not in epubcheck 5.4.0's package-30.sch (epub-test-books
       link-alternate-refines). -->
  <pattern id="link-alternate-no-refines">
    <rule context="opf:link[contains(concat(' ', normalize-space(@rel), ' '), ' alternate ')]">
      <assert test="not(@refines)"
        >an "alternate" link must not have a "refines" attribute</assert>
    </rule>
  </pattern>

  <pattern id="link-voicing-needs-refines">
    <rule context="opf:link[contains(concat(' ', normalize-space(@rel), ' '), ' voicing ')]">
      <assert test="@refines"
        >a "voicing" link must have a "refines" attribute</assert>
    </rule>
  </pattern>

  <!-- D.8 Media Overlays vocabulary — active-class/playback-active-class
       cardinality (single-class-name and no-refines are already checked
       above, from the CSS-029/030 increment). -->

  <pattern id="media-active-class-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'media:active-class']) &lt;= 1"
        >the "media:active-class" property must not occur more than one time</assert>
    </rule>
  </pattern>

  <pattern id="media-playback-active-class-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'media:playback-active-class']) &lt;= 1"
        >the "media:playback-active-class" property must not occur more than one time</assert>
    </rule>
  </pattern>

  <!-- 8.2/8.3 Layout Rendering Control — rendition:layout/orientation/
       spread/flow are always package-global properties (never used with
       @refines, unlike the D.3 metadata-refinement properties above), each
       with a closed enum of valid values and a "declared only once"
       cardinality rule. Confirmed via real corpus fixtures
       (epub3/08-layout/files/rendition-*-global-*.opf). -->

  <!-- "roll" is EPUB 3.4's webtoon layout (w3c/epubcheck#1651, open and
       unimplemented there). Accepting it is *permissive*: epubcheck 5.3.0
       still reports it, so shipping first costs a false negative against
       epubcheck-as-it-is-today and removes a false positive against the
       spec-as-it-will-be. That direction needs no advisory flag; the
       restrictive half of #1651 (a roll spine must be fixed-layout; no
       per-spine layout overrides beside it) does, and is separate.

       Only the global value gains it. #1651 asks for the value on
       `rendition:layout`, and says spine overrides may not accompany roll at
       all, so `KNOWN_ITEMREF_PROPERTIES` deliberately does not grow a
       `rendition:layout-roll`. -->
  <pattern id="rendition-layout-value">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:layout']">
      <assert test="normalize-space(.) = 'reflowable' or normalize-space(.) = 'pre-paginated' or normalize-space(.) = 'roll'"
        >The value of the "rendition:layout" property must be "reflowable", "pre-paginated" or "roll"</assert>
    </rule>
  </pattern>

  <pattern id="rendition-layout-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'rendition:layout'][not(@refines)]) &lt;= 1"
        >The "rendition:layout" property must not occur more than one time as a global value</assert>
    </rule>
  </pattern>

  <pattern id="rendition-layout-no-refines">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:layout']">
      <assert test="not(@refines)"
        >the "rendition:layout" property must not be used with a "refines" attribute</assert>
    </rule>
  </pattern>

  <pattern id="rendition-orientation-value">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:orientation']">
      <assert test="normalize-space(.) = 'auto' or normalize-space(.) = 'landscape' or normalize-space(.) = 'portrait'"
        >The value of the "rendition:orientation" property must be "auto", "landscape", or "portrait"</assert>
    </rule>
  </pattern>

  <pattern id="rendition-orientation-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'rendition:orientation'][not(@refines)]) &lt;= 1"
        >The "rendition:orientation" property must not occur more than one time as a global value</assert>
    </rule>
  </pattern>

  <pattern id="rendition-orientation-no-refines">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:orientation']">
      <assert test="not(@refines)"
        >the "rendition:orientation" property must not be used with a "refines" attribute</assert>
    </rule>
  </pattern>

  <pattern id="rendition-spread-value">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:spread']">
      <assert test="normalize-space(.) = 'auto' or normalize-space(.) = 'none' or normalize-space(.) = 'landscape' or normalize-space(.) = 'portrait' or normalize-space(.) = 'both'"
        >The value of the "rendition:spread" property must be "auto", "none", "landscape", "portrait", or "both"</assert>
    </rule>
  </pattern>

  <pattern id="rendition-spread-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'rendition:spread'][not(@refines)]) &lt;= 1"
        >The "rendition:spread" property must not occur more than one time as a global value</assert>
    </rule>
  </pattern>

  <pattern id="rendition-spread-no-refines">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:spread']">
      <assert test="not(@refines)"
        >the "rendition:spread" property must not be used with a "refines" attribute</assert>
    </rule>
  </pattern>

  <pattern id="rendition-flow-value">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:flow']">
      <assert test="normalize-space(.) = 'auto' or normalize-space(.) = 'paginated' or normalize-space(.) = 'scrolled-continuous' or normalize-space(.) = 'scrolled-doc'"
        >The value of the "rendition:flow" property must be "auto", "paginated", "scrolled-continuous", or "scrolled-doc"</assert>
    </rule>
  </pattern>

  <pattern id="rendition-flow-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'rendition:flow'][not(@refines)]) &lt;= 1"
        >The "rendition:flow" property must not occur more than one time as a global value</assert>
    </rule>
  </pattern>

  <pattern id="rendition-flow-no-refines">
    <rule context="opf:meta[normalize-space(@property) = 'rendition:flow']">
      <assert test="not(@refines)"
        >the "rendition:flow" property must not be used with a "refines" attribute</assert>
    </rule>
  </pattern>

  <!-- rendition:viewport (deprecated) cardinality; the deprecated-usage
       warning (OPF-086, every occurrence) and syntax check are hand-coded
       in opf.rs since they reuse the layout.rs viewport-grammar parser. -->
  <pattern id="rendition-viewport-cardinality">
    <rule context="opf:package/opf:metadata">
      <assert test="count(opf:meta[normalize-space(@property) = 'rendition:viewport'][not(@refines)]) &lt;= 1"
        >The "rendition:viewport" property must not occur more than one time as a global value</assert>
    </rule>
  </pattern>
</schema>
