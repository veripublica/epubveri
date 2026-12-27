//! Why a rule exists: a short explanation per rule, with the clause it comes
//! from. The report says *what* is wrong in one line; this is the rest, for
//! the reader who asks (`epubveri --explain RSC-007`).
//!
//! **What may be written here.**
//!
//! - A quote is the specification's own words, copied, and its link opens at
//!   the section that holds them.
//! - Where no clause states the rule, the entry says so in `note` and says
//!   what we follow instead. An explanation that borrows a nearby clause would
//!   be a false statement in the user's hands.
//! - `repair` says what usually repairs it. It may not be true of every book,
//!   so it never says "must".
//!
//! Entries are keyed by `rule`, because one id can stand for many rules
//! (RSC-005) with nothing in common. Only the rules listed are explained.

/// One passage of a specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clause {
    /// The specification and its version: `EPUB 3.3`.
    pub spec: &'static str,
    /// The section as the specification numbers it.
    pub section: &'static str,
    pub url: &'static str,
    pub quote: &'static str,
}

/// Why one rule, or a few rules that are one rule in different files, exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    /// The message id these rules are reported under.
    pub id: &'static str,
    /// The `rule` keys this explains (`Message::rule`).
    pub rules: &'static [&'static str],
    pub title: &'static str,
    pub why: &'static str,
    /// Empty when no specification states the rule; `note` then says so.
    pub clauses: &'static [Clause],
    pub note: Option<&'static str>,
    pub repair: &'static str,
}

const OPF2: &str = "OPF 2.0.1 (EPUB 2)";
const OPS2: &str = "OPS 2.0.1 (EPUB 2)";
const OCF2: &str = "OCF 2.0.1 (EPUB 2)";
const EPUB33: &str = "EPUB 3.3";
const EPUB34: &str = "EPUB 3.4 (a draft)";

const OCF2_URL: &str = "https://idpf.org/epub/20/spec/OCF_2.0.1_draft.doc";

const URLS_IN_CONTAINER: &str = "4.2.5";
const URLS_IN_CONTAINER_URL: &str = "https://www.w3.org/TR/epub-33/#sec-container-iri";

/// Every explanation, in id order.
pub const EXPLANATIONS: &[Explanation] = &[
    Explanation {
        id: crate::ids::CSS_008,
        rules: &[
            "css.declaration.malformed_shape",
            "css.declaration.missing_value",
            "css.declaration.nested_at_rule",
            "css.declaration.nested_rule",
            "css.rule.missing_selector",
            "css.selector.undeclared_namespace_prefix",
            "css.stylesheet.bad_token",
            "css.stylesheet.invalid_escape",
            "css.stylesheet.invalid_selector",
            "css.stylesheet.misplaced_at_rule",
            "css.stylesheet.unterminated",
            "css.stylesheet.unterminated_comment",
            "css.stylesheet.unterminated_string",
            "css.stylesheet.unterminated_url",
        ],
        title: "The style sheet has a syntax error",
        why: "CSS does not stop at an error. It drops the part it cannot read and goes on. So the book opens, and some of its styling is missing. An error in one place can also take what follows with it: after a brace or a comment that is never closed, the rest of the file may be lost.",
        clauses: &[
            Clause {
                spec: OPF2,
                section: "1.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section1.4.1.2",
                quote: "each file whose manifest entry identifies it as being in one of the OPS Core Media Types conforms as defined for those MIME media types",
            },
            Clause {
                spec: "CSS2 (1998)",
                section: "3.1",
                url: "https://www.w3.org/TR/1998/REC-CSS2-19980512/conform.html",
                quote: "A valid CSS2 style sheet must be written according to the grammar of CSS2",
            },
        ],
        note: Some(
            "This is an error in an EPUB 2 book only. EPUB 3.3 does not ask that a style sheet be free of syntax errors, so in an EPUB 3 book it is a usage note and the book stays valid. epubcheck reports an error in both.",
        ),
        repair: "Look at the line the message names and at the one before it. Often a semicolon, a closing brace or a colon is missing. A CSS editor or the W3C CSS validator shows the same place.",
    },
    Explanation {
        id: crate::ids::CSS_008,
        rules: &[
            "css.css2.at_rule",
            "css.css2.at_rule_misplaced",
            "css.css2.at_rule_prelude",
            "css.css2.declaration_in_media",
            "css.css2.font_face_descriptor",
            "css.css2.media_query",
            "css.css2.namespace",
            "css.css2.nested_rule",
            "css.css2.property.later",
            "css.css2.property.undefined",
            "css.css2.property.vendor_prefixed",
            "css.css2.selector",
            "css.css2.value",
        ],
        title: "An EPUB 2 style sheet uses CSS that CSS2 does not have",
        why: "EPUB 2 takes its style sheets from CSS2, a standard of 1998. What CSS gained later, such as media queries, @supports, rounded corners or names that begin with -webkit-, is not part of it. Many reading systems understand it anyway, but an EPUB 2 reading system need not.",
        clauses: &[
            Clause {
                spec: OPF2,
                section: "1.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section1.4.1.2",
                quote: "each file whose manifest entry identifies it as being in one of the OPS Core Media Types conforms as defined for those MIME media types",
            },
            Clause {
                spec: "CSS2 (1998)",
                section: "3.1",
                url: "https://www.w3.org/TR/1998/REC-CSS2-19980512/conform.html",
                quote: "it must contain only at-rules, property names, and property values defined in this specification",
            },
        ],
        note: Some(
            "OPS 2.0.1, section 1.3.7, gives CSS 2.0 as what the type text/css means. The few names OPS adds itself, such as oeb-column-number, are accepted. In an EPUB 3 book none of this is reported.",
        ),
        repair: "Remove what the message names, or replace it with CSS2 that looks close enough. Look first whether the rule is meant for one reading system, such as @media amzn-kf8 for Kindle: without it the book looks different there. If the book needs the newer CSS, making it an EPUB 3 is the other way, and that needs a navigation document.",
    },
    Explanation {
        id: crate::ids::CSS_028,
        rules: &["css.font_face.declared"],
        title: "The style sheet declares a font",
        why: "This is information, not a fault. It says that the style sheet declares a font with @font-face. If the rule names a font file, you can check that the file is in the book and that its licence allows it to be there.",
        clauses: &[],
        note: Some(
            "No specification asks for this message. It follows epubcheck, which reports it for every @font-face declaration; epubveri says it once for each @font-face rule.",
        ),
        repair: "Nothing needs repair.",
    },
    Explanation {
        id: crate::ids::HTM_062,
        rules: &["svg.reference.deprecated_xlink_href"],
        title: "An SVG element uses the old form of href",
        why: "SVG once took its links from another standard, XLink, and wrote them xlink:href. SVG 2 has an href of its own. The old form still works, so this is a note and not an error.",
        clauses: &[Clause {
            spec: "SVG 2",
            section: "16.1.6",
            url: "https://www.w3.org/TR/SVG2/linking.html#XLinkRefAttrs",
            quote: "This usage is now deprecated and instead URL references should be specified using the ‘href’ attribute without a namespace.",
        }],
        note: None,
        repair: "Add an href with the same value. The xlink:href may stay beside it: SVG 2 allows both, and older reading systems may know only the old one.",
    },
    Explanation {
        id: crate::ids::NCX_001,
        rules: &["ncx.uid.package_identifier_mismatch"],
        title: "The NCX and the package name different identifiers",
        why: "The NCX (the EPUB 2 table of contents) repeats the book's unique identifier in its \
              dtb:uid meta. The two values belong to one book, so they have to be the same. They \
              usually drift apart when a program gives the package a new identifier and leaves the \
              NCX alone.",
        clauses: &[
            Clause {
                spec: OPF2,
                section: "2.4.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.4.2",
                quote: "the only required meta is that which contains a content reference to the OPF unique ID",
            },
            Clause {
                spec: "ANSI/NISO Z39.86-2005, the NCX's own standard",
                section: "8",
                url: "https://daisy.org/activities/standards/daisy/daisy-3/z39-86-2005-r2012-specifications-for-the-digital-talking-book/",
                quote: "The value is the same as that of the dc:Identifier element referenced by the unique-identifier attribute on the package file’s package element.",
            },
        ],
        note: None,
        repair: "Copy the package's identifier into the content attribute of the NCX's dtb:uid meta.",
    },
    Explanation {
        id: crate::ids::OBS_001,
        rules: &[
            "css.outdated_prefixed_property",
            "css.outdated_prefixed_value",
            "ncx.outdated_navigation",
            "ocf.encryption.outdated_font_obfuscation",
            "opf.collection.outdated",
            "opf.content_document.outdated_manifest_fallback",
            "opf.guide.outdated",
            "opf.itemref.outdated_property",
            "opf.metadata.outdated_meta_element",
            "opf.metadata.outdated_property",
        ],
        title: "The book uses a feature that EPUB 3.4 calls outdated",
        why: "EPUB 3.4 lists features that are still allowed but no longer advised: the NCX and the guide in an EPUB 3 book, font obfuscation, manifest fallbacks for images, CSS names that begin with -epub-, and some others. The book is valid with them.",
        clauses: &[Clause {
            spec: EPUB34,
            section: "E.1",
            url: "https://www.w3.org/TR/epub-34/#sec-obs-conform",
            quote: "EPUB publications MAY include outdated features defined in this section, but their usage MUST conform to their referenced definitions.",
        }],
        note: Some(
            "The same section advises checkers not to issue alerts about outdated features. epubveri follows epubcheck, which has this message, and gives it only as a usage note.",
        ),
        repair: "Nothing needs repair. In a new book, leave the feature out unless an old reading system you care about needs it.",
    },
    Explanation {
        id: crate::ids::OPF_003,
        rules: &["opf.container.resource_not_in_manifest"],
        title: "A file in the book is not in the manifest",
        why: "The manifest is the book's list of its files. A reading system may not unpack a file that is not listed, or may refuse to open it. If the book uses the file, it may be missing for the reader. If nothing uses it, it only makes the book larger.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "5.6.1",
                url: "https://www.w3.org/TR/epub-33/#sec-manifest-elem",
                quote: "the manifest MUST list all publication resources regardless of whether they are container resources or remote resources",
            },
            Clause {
                spec: OPF2,
                section: "2.3",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3",
                quote: "The required manifest must provide a list of all the files that are part of the publication",
            },
        ],
        note: Some(
            "This is a usage note and not an error, because a file that lies in the EPUB is not always part of the publication. When epubveri sees that a page uses the file, it reports that on its own, but it cannot see every use: a script may load a file by a name it puts together.",
        ),
        repair: "Add the file to the manifest if the book uses it. Before you delete it, search the pages, style sheets and scripts for its name. Files left by the system or an editor are the usual case, and those can go.",
    },
    Explanation {
        id: crate::ids::OPF_014,
        rules: &[
            "opf.content_document.property_used_undeclared",
            "svg.properties.undeclared",
        ],
        title: "A file uses a feature its manifest item does not declare",
        why: "A reading system reads the manifest before it opens a file, and prepares for what the \
              item declares: scripting, MathML, SVG, remote resources. A feature that is used and not \
              declared may not work.",
        clauses: &[Clause {
            spec: EPUB33,
            section: "5.6.2.1",
            url: "https://www.w3.org/TR/epub-33/#sec-item-resource-properties",
            quote: "EPUB creators MUST set the following properties whenever a resource referenced by an item element matches their respective definitions: mathml remote-resources scripted svg switch",
        }],
        note: None,
        repair: "Add the property the message names to the properties attribute of that file's \
                 manifest item, or remove the feature from the file.",
    },
    Explanation {
        id: crate::ids::OPF_030,
        rules: &["opf.package.unique_identifier_unresolved"],
        title: "The package does not say which identifier is the book's own",
        why: "A book can have several identifiers, an ISBN and a UUID for example. The package's \
              unique-identifier attribute holds the id of the one that names this book. When no \
              dc:identifier has that id, the book has no unique identifier.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "5.5.3.1.1",
                url: "https://www.w3.org/TR/epub-33/#sec-opf-dcidentifier",
                quote: "This dc:identifier element MUST specify an id attribute whose value is referenced from the package element's unique-identifier attribute.",
            },
            Clause {
                spec: OPF2,
                section: "1.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section1.4.1.2",
                quote: "the unique-identifier attribute of the package element is a correct XML IDREF to a Dublin Core identifier element",
            },
        ],
        note: None,
        repair: "Give the right dc:identifier the id that unique-identifier names, or change \
                 unique-identifier to the id it has. If the book has obfuscated fonts, choose the \
                 identifier they were made with: their key comes from it, and with another one the \
                 fonts cannot be read.",
    },
    Explanation {
        id: crate::ids::OPF_031,
        rules: &["opf.guide.reference_not_in_manifest"],
        title: "The guide names a file that is not in the manifest",
        why: "The guide points to parts of the book, such as the cover or the start of the text. Each of its entries has to name a file from the manifest. An entry often stays behind when the file it named is renamed or removed.",
        clauses: &[Clause {
            spec: OPF2,
            section: "2.6",
            url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.6",
            quote: "Each reference must have an href attribute referring to an OPS Content Document included in the manifest",
        }],
        note: Some(
            "The guide belongs to EPUB 2. An EPUB 3 book may still carry one, and it is held to the same sentence.",
        ),
        repair: "Correct the href, or remove the reference. An empty guide can be removed whole.",
    },
    Explanation {
        id: crate::ids::PKG_005,
        rules: &["ocf.mimetype.extra_field"],
        title: "The mimetype entry carries extra data in its ZIP header",
        why: "The first bytes of an EPUB file say that it is one: the word mimetype and then application/epub+zip, each at a fixed place. Some ZIP programs store more in the header, such as file times, and that moves the second one away from its place.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "4.3.3",
                url: "https://www.w3.org/TR/epub-33/#sec-zip-container-mime",
                quote: "EPUB creators MUST NOT include an extra field in its ZIP header.",
            },
            Clause {
                spec: OCF2,
                section: "4",
                url: OCF2_URL,
                quote: "there MUST NOT be an extra field in its ZIP header",
            },
        ],
        note: None,
        repair: "Pack the book again with a program that knows EPUB. On macOS or Linux the zip command does it, from inside the book's folder: zip -X0 new.epub mimetype, and then zip -Xr9D new.epub * -x mimetype new.epub. There must be no new.epub in the folder before, because zip would add to it and keep its order.",
    },
    Explanation {
        id: crate::ids::PKG_006,
        rules: &["ocf.mimetype.not_first_entry"],
        title: "The mimetype file is not the first in the ZIP",
        why: "An EPUB file begins with a small file named mimetype. Programs read it to see that the ZIP is a book, without unpacking it. It is out of place, or missing, when a folder was packed with an ordinary ZIP program.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "4.3.3",
                url: "https://www.w3.org/TR/epub-33/#sec-zip-container-mime",
                quote: "EPUB creators MUST include the mimetype file as the first file in the OCF ZIP container.",
            },
            Clause {
                spec: OCF2,
                section: "4",
                url: OCF2_URL,
                quote: "The first file in the ZIP Container MUST be a file by the ASCII name of ‘mimetype’",
            },
        ],
        note: None,
        repair: "If the file is missing, make one that holds application/epub+zip and nothing else, not even a line break. Pack the book again with a program that knows EPUB. On macOS or Linux the zip command does it, from inside the book's folder: zip -X0 new.epub mimetype, and then zip -Xr9D new.epub * -x mimetype new.epub. There must be no new.epub in the folder before, because zip would add to it and keep its order.",
    },
    Explanation {
        id: crate::ids::PKG_010,
        rules: &["ocf.filename.contains_space"],
        title: "A file name contains a space",
        why: "A space is allowed in a file name, but a link has to write it as %20, and some older \
              reading systems get that wrong and do not find the file.",
        clauses: &[Clause {
            spec: EPUB33,
            section: "4.2.3",
            url: "https://www.w3.org/TR/epub-33/#sec-container-filenames",
            quote: "For compatibility with older reading systems, file names SHOULD NOT contain SPACE (U+0020) characters.",
        }],
        note: Some(
            "EPUB 2 has no such sentence. There the warning follows epubcheck, for the same reason.",
        ),
        repair: "Rename the file without spaces and update every link to it.",
    },
    Explanation {
        id: crate::ids::RSC_001,
        rules: &["opf.manifest_item.missing_resource"],
        title: "The manifest lists a file that is not in the book",
        why: "The manifest says the file is there, and it is not. The file was deleted or renamed, or its name is written differently. Upper and lower case matter: Images/a.png and images/a.png are two different files, even on a computer that treats them as one.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: URLS_IN_CONTAINER,
                url: URLS_IN_CONTAINER_URL,
                quote: "all relative-URL-with-fragment strings [url] MUST, after parsing, be equal to the content URL of an existing file in the OCF abstract container",
            },
            Clause {
                spec: OPF2,
                section: "2.3",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3",
                quote: "The required manifest must provide a list of all the files that are part of the publication",
            },
        ],
        note: Some(
            "The EPUB 2 sentence asks for a list of the book's files. The rule is drawn from it: a file that is not there is not one of them.",
        ),
        repair: "Correct the href, put the file back, or remove the item. If you remove it, remove what points to it too: by its id, an itemref in the spine, a fallback, a media-overlay or the EPUB 2 cover meta; by its path, links and images in the pages and entries in the table of contents.",
    },
    Explanation {
        id: crate::ids::RSC_005,
        rules: &["ncx.ids.invalid_ncname"],
        title: "An id in the NCX is not an XML name",
        why: "An id in the NCX has to be an XML name: it begins with a letter or an underscore, and \
              goes on with letters, digits, hyphens, underscores and full stops. A number, or a UUID \
              that begins with a digit or a brace, is not one.",
        clauses: &[
            Clause {
                spec: OPF2,
                section: "2.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.4.1.2",
                quote: "The NCX file must be a valid XML document conforming to ncx-2005-1.dtd",
            },
            Clause {
                spec: "XML 1.0",
                section: "3.3.1",
                url: "https://www.w3.org/TR/xml/#id",
                quote: "Values of type ID MUST match the Name production.",
            },
        ],
        note: Some(
            "A colon is refused too. The DTD allows it, as XML 1.0 does. Namespaces in XML 1.0, \
             section 7, does not: in a document that is namespace-valid, no ID contains a colon.",
        ),
        repair: "Put a letter or a word in front of the id, for example \"id-\", and replace the \
                 characters that are not allowed.",
    },
    Explanation {
        id: crate::ids::RSC_005,
        rules: &["opf.content_document.schema_violation"],
        title: "The markup breaks the rules of this EPUB version",
        why: "EPUB fixes what a content document may hold. EPUB 3 takes HTML, written as XML. EPUB 2 \
              takes a fixed set of XHTML 1.1 modules, so what HTML added or kept later, such as \
              section, figure, u or the start attribute of ol, is not part of it. A browser shows \
              such a page anyway. A reading system or a shop need not. An element the version has can \
              still be in the wrong place, such as a p inside a p, or lack an attribute it needs.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "6.1.2",
                url: "https://www.w3.org/TR/epub-33/#sec-xhtml-req",
                quote: "MUST conform to the conformance criteria for all document constructs defined by [html] unless explicitly overridden",
            },
            Clause {
                spec: OPS2,
                section: "1.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPS_2.0.1_draft.htm#Section1.4.1.2",
                quote: "it is a valid XML document according to the NVDL schema interaction provided in Appendix A",
            },
            Clause {
                spec: OPS2,
                section: "1.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPS_2.0.1_draft.htm#Section1.4.1.2",
                quote: "all XHTML elements and attributes not contained in an Inline XML Island are drawn from the XHTML subset identified in this document",
            },
        ],
        note: Some(
            "The EPUB 2 modules are listed in OPS 2.0.1, section 2.2.1; section 2.3 limits some of \
             them further.",
        ),
        repair: "When the version lacks the element or attribute, use one it has, or CSS for what is \
                 only appearance. When it is in the wrong place, move it or close the element around \
                 it first. When something is missing, add it. If the book was written for HTML5, \
                 making it an EPUB 3 is often less work, but it then needs a navigation document.",
    },
    Explanation {
        id: crate::ids::RSC_005,
        rules: &["opf.package.opf_identifier_not_empty"],
        title: "A dc:identifier has no value",
        why: "An identifier names the book, and an empty one names nothing.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "5.5.2",
                url: "https://www.w3.org/TR/epub-33/#sec-metadata-values",
                quote: "These elements MUST have non-empty values after leading and trailing ASCII whitespace [infra] is stripped",
            },
            Clause {
                spec: OPF2,
                section: "2.2.10",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.2.10",
                quote: "A string or number used to uniquely identify the resource.",
            },
        ],
        note: Some(
            "The EPUB 2 sentence is a definition. The rule is drawn from it: an empty element is not \
             such a string.",
        ),
        repair: "Remove the empty element if the book has another identifier. If it is the one \
                 unique-identifier names, give it a value, such as a new UUID. If the book has \
                 obfuscated fonts, it needs the identifier they were made with: their key comes from \
                 it, and with another one the fonts cannot be read.",
    },
    Explanation {
        id: crate::ids::RSC_007,
        rules: &[
            "css.font_face.missing_target",
            "css.url.missing_resource",
            "ocf.encryption.missing_resource",
            "opf.content_document.reference_missing_resource",
            "opf.dictionary.search_key_group_href_missing_resource",
            "opf.guide.reference_missing_resource",
            "opf.ncx.content_src_missing_resource",
            "smil.audio.missing_resource",
            "smil.text.missing_resource",
            "smil.textref.missing_resource",
            "svg.reference_missing_resource",
        ],
        title: "A reference names a file that is not in the book",
        why: "The reader sees a missing picture, the wrong font or a link that goes nowhere. Upper and \
              lower case matter: Styles/a.css and styles/a.css are two different files, even on a \
              computer that treats them as one.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: URLS_IN_CONTAINER,
                url: URLS_IN_CONTAINER_URL,
                quote: "all relative-URL-with-fragment strings [url] MUST, after parsing, be equal to the content URL of an existing file in the OCF abstract container",
            },
            Clause {
                spec: OPF2,
                section: "2.3",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3",
                quote: "The required manifest must provide a list of all the files that are part of the publication",
            },
            Clause {
                spec: OPF2,
                section: "2.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.4.1.2",
                quote: "The URI specified by the src of the content element for navMap, pageList, and navList elements must resolve to OPS Content Document fragments.",
            },
            Clause {
                spec: OPF2,
                section: "2.6",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.6",
                quote: "Each reference must have an href attribute referring to an OPS Content Document included in the manifest",
            },
            Clause {
                spec: OPS2,
                section: "2.3.4",
                url: "https://idpf.org/epub/20/spec/OPS_2.0.1_draft.htm#Section2.3.4",
                quote: "The required URI attribute, src, is used to reference the image resource, which must be listed in the Manifest.",
            },
        ],
        note: Some(
            "The path in the message is the one the reference leads to, counted from the top of the \
             EPUB file. EPUB 2 speaks of references in the NCX, in the guide and in img. For the \
             others, such as links and style sheets, the manifest decides: it has to list every file \
             of the book, and a file that is not there cannot be listed.",
        ),
        repair: "Compare that path with the files in the book. Correct the reference, put the missing \
                 file back, or remove the reference.",
    },
    Explanation {
        id: crate::ids::RSC_012,
        rules: &[
            "opf.collection.link_fragment_not_defined",
            "opf.content_document.dangling_fragment",
            "opf.dictionary.search_key_group_fragment_not_defined",
            "opf.guide.reference_fragment_not_defined",
            "opf.ncx.content_fragment_not_defined",
            "opf.smil.text_fragment_not_defined",
            "opf.smil.textref_fragment_not_defined",
            "svg.fragment_missing_target",
        ],
        title: "A link points to a place that does not exist",
        why: "The part of a link after # is the id of an element in the target file. When no element \
              has that id, the link opens the file but not the note, the chapter or the page it was \
              meant for.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "7.3",
                url: "https://www.w3.org/TR/epub-33/#sec-nav-def-model",
                quote: "MUST, in the case of the toc nav, landmarks nav and page-list nav, resolve to a top-level content document or fragment therein",
            },
            Clause {
                spec: EPUB33,
                section: "9.3.2.2",
                url: "https://www.w3.org/TR/epub-33/#sec-media-overlays-fragids",
                quote: "For XHTML and SVG content documents, the URL-fragment string SHOULD be a reference to a specific element via its ID, or an SVG Fragment Identifier [svg], respectively.",
            },
            Clause {
                spec: OPF2,
                section: "2.4.1.2",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.4.1.2",
                quote: "The URI specified by the src of the content element for navMap, pageList, and navList elements must resolve to OPS Content Document fragments.",
            },
        ],
        note: Some(
            "The specifications say this of the EPUB 3 navigation document and the EPUB 2 NCX, and \
             recommend it for media overlays. For the other links no clause says it in so many words, \
             and the error follows epubcheck.",
        ),
        repair: "Give the target element the id, or change the link to an id that is there. Ids are \
                 case-sensitive.",
    },
    Explanation {
        id: crate::ids::RSC_020,
        rules: &[
            "css.url.malformed_absolute_url",
            "css.url.malformed_relative_url",
            "opf.content_document.malformed_absolute_url",
            "opf.content_document.malformed_relative_url",
            "opf.guide.reference_malformed_url",
            "opf.guide.reference_unencoded_space",
            "opf.link.malformed_url",
            "opf.manifest_item.malformed_href",
            "opf.manifest_item.unencoded_space_in_href",
            "opf.ncx.content_src_malformed_url",
            "opf.ncx.content_src_unencoded_space",
        ],
        title: "An address is not written as a URL",
        why: "Some characters may not stand as they are in a URL. The usual one is the space, which is \
              written %20. Many programs repair such an address without a word, and not all in the \
              same way. The name of a web site has rules of its own: there is something between every \
              two dots, and a port after it is a number up to 65535. In EPUB 3 a comma or a bracket may \
              not stand in the name, and no user name before it.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: URLS_IN_CONTAINER,
                url: URLS_IN_CONTAINER_URL,
                quote: "any URL string MUST be an absolute-url-with-fragment string or a valid-relative-ocf-URL-with-fragment string",
            },
            Clause {
                spec: OPF2,
                section: "2.3",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3",
                quote: "href (a URI; if relative, the URI is interpreted as relative to the OPF Package Document file containing the reference)",
            },
            Clause {
                spec: OPS2,
                section: "2.3.1",
                url: "https://idpf.org/epub/20/spec/OPS_2.0.1_draft.htm#Section2.3.1",
                quote: "A number of attributes reference resources using URI values (Uniform Resource Identifier, see RFC 2396, http://www.ietf.org/rfc/rfc2396.txt).",
            },
        ],
        note: None,
        repair: "Write a space as %20, and a % that begins no such code as %25. The file itself keeps \
                 its name. A backslash is usually meant as a slash: images/a.png, not images\\a.png. In \
                 the name of a web site nothing can be encoded; there the address itself is wrong.",
    },
    Explanation {
        id: crate::ids::RSC_032,
        rules: &[
            "css.url.foreign_resource_no_fallback",
            "foreign.candidate_group.no_fallback",
            "foreign.single.no_fallback",
            "opf.guide.reference_foreign_no_fallback",
        ],
        title: "A file of an unusual type has nothing to show in its place",
        why: "EPUB names the file types every reading system can show, such as JPEG and PNG. A book may use another type, such as TIFF, if it also gives something to show in its place. Without that, some readers see nothing.",
        clauses: &[
            Clause {
                spec: EPUB33,
                section: "3.3",
                url: "https://www.w3.org/TR/epub-33/#sec-foreign-resources",
                quote: "EPUB creators MUST provide fallbacks for foreign resources",
            },
            Clause {
                spec: OPF2,
                section: "2.3.1.1",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3.1.1",
                quote: "An item that specifies a resource that is not an OPS Core Media Type (e.g. a non-core image type, a text file, a PDF file) must have a fallback specified (excepting those with inherent or exempted fallbacks as detailed above in Section 2.3.1)",
            },
        ],
        note: Some(
            "Fonts need none. In EPUB 3 neither do video in a video element, what a link or track element refers to, and a file that is neither in the spine nor used in a page. In EPUB 2 the content of an object element is its fallback. The alt text of an img is not accepted as one: OPF 2.0.1, section 2.3.1, says it is, but OPS 2.0.1, section 1.3.7, asks for a file of a listed type, and so does EPUB 3.",
        ),
        repair: "Convert the file to a type from the list. If it has to stay, give its manifest item a fallback attribute with the id of an item of a listed type. In EPUB 3 a picture or audio element can also offer a second source. If the type in the manifest is wrong, correct it.",
    },
    Explanation {
        id: crate::ids::SPEC_002,
        rules: &["opf.manifest_item.non_core_without_fallback"],
        title: "An EPUB 2 manifest item of an unusual type has no fallback",
        why: "EPUB 2 names the file types every reading system supports. An item of another type, such as a PDF or a text file, needs a fallback: the id of another item that can be shown in its place. This holds even when no page of the book uses the file.",
        clauses: &[Clause {
            spec: OPF2,
            section: "2.3.1.1",
            url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.3.1.1",
            quote: "An item that specifies a resource that is not an OPS Core Media Type (e.g. a non-core image type, a text file, a PDF file) must have a fallback specified (excepting those with inherent or exempted fallbacks as detailed above in Section 2.3.1)",
        }],
        note: Some(
            "Embedded fonts need none. epubcheck does not check this for an item that nothing uses.",
        ),
        repair: "If the book does not need the file, remove the item and the file. If it does, give the item a fallback attribute with the id of an item of a supported type. If the media type is wrong, correct it.",
    },
];

/// The explanations for a message id (`RSC-007`) or a `rule` key. An id can
/// have several, one per kind of fault. Empty when there is none yet. Letter
/// case does not matter, and neither does `_` for `-` in an id.
pub fn explain(query: &str) -> Vec<&'static Explanation> {
    let q = query.trim();
    // `HTM_062` is written with `_` in the id itself, so both sides are read
    // the same way.
    let id = q.replace('_', "-");
    EXPLANATIONS
        .iter()
        .filter(|e| {
            e.id.replace('_', "-").eq_ignore_ascii_case(&id)
                || e.rules.iter().any(|r| r.eq_ignore_ascii_case(q))
        })
        .collect()
}

impl std::fmt::Display for Explanation {
    /// Plain text, wrapped at 78 columns, ending in a line break. Links and
    /// keys are never broken.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{}: {}\n", self.id, self.title)?;
        wrap(f, "", self.why)?;
        for c in self.clauses {
            writeln!(f, "\n{}, section {}:", c.spec, c.section)?;
            wrap(f, "  ", &format!("\"{}\"", c.quote))?;
            writeln!(f, "  {}", c.url)?;
        }
        if let Some(note) = self.note {
            writeln!(f)?;
            wrap(f, "", &format!("Note: {note}"))?;
        }
        writeln!(f)?;
        wrap(f, "", &format!("To repair it: {}", self.repair))?;
        writeln!(f, "\nRule keys:")?;
        for r in self.rules {
            writeln!(f, "  {r}")?;
        }
        Ok(())
    }
}

fn wrap(f: &mut std::fmt::Formatter<'_>, indent: &str, text: &str) -> std::fmt::Result {
    let mut line = String::new();
    for word in text.split(' ') {
        if !line.is_empty() && indent.len() + line.chars().count() + 1 + word.chars().count() > 78 {
            writeln!(f, "{indent}{line}")?;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    writeln!(f, "{indent}{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_and_a_rule_key_both_find_their_explanation() {
        assert_eq!(explain("RSC-007").len(), 1);
        assert_eq!(explain("rsc-007"), explain("RSC_007"));
        assert_eq!(explain("css.url.missing_resource"), explain("RSC-007"));
        // One id, several unrelated rules: the id gives all, the key one.
        assert!(explain("RSC-005").len() > 1);
        assert_eq!(explain("ncx.ids.invalid_ncname").len(), 1);
        assert_eq!(explain("HTM-062").len(), 1);
        assert_eq!(explain("HTM-062"), explain("htm_062"));
        assert!(explain("XYZ-999").is_empty());
        assert!(explain("").is_empty());
    }

    /// A key that no code emits is a promise nobody keeps, and a renamed rule
    /// would leave its explanation behind without a word.
    #[test]
    fn every_key_is_emitted_and_explained_once() {
        fn sources(dir: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    sources(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("explain.rs") {
                    out.push_str(&std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let mut src = String::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut src,
        );
        let mut seen = std::collections::HashSet::new();
        for e in EXPLANATIONS {
            for r in e.rules {
                assert!(src.contains(&format!("\"{r}\"")), "{r} is never emitted");
                assert!(seen.insert(r), "{r} is explained twice");
            }
            assert!(!e.clauses.is_empty() || e.note.is_some(), "{}", e.title);
        }
        assert!(EXPLANATIONS.is_sorted_by_key(|e| e.id));
    }

    #[test]
    fn the_text_is_wrapped_and_links_are_whole() {
        for e in EXPLANATIONS {
            let text = e.to_string();
            for l in text.lines() {
                assert!(l.chars().count() <= 78 || l.contains("https://"), "{l}");
            }
            for c in e.clauses {
                assert!(text.contains(c.url));
            }
        }
    }
}
