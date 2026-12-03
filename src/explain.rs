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
const EPUB33: &str = "EPUB 3.3";

const URLS_IN_CONTAINER: &str = "4.2.5";
const URLS_IN_CONTAINER_URL: &str = "https://www.w3.org/TR/epub-33/#sec-container-iri";

/// Every explanation, in id order.
pub const EXPLANATIONS: &[Explanation] = &[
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
                section: "5.4",
                url: "https://www.w3.org/TR/epub-33/#sec-package-elem",
                quote: "The unique-identifier attribute takes an IDREF [xml] that identifies the dc:identifier element that provides the preferred, or primary, identifier.",
            },
            Clause {
                spec: OPF2,
                section: "2.1",
                url: "https://idpf.org/epub/20/spec/OPF_2.0.1_draft.htm#Section2.1",
                quote: "The package element must specify a value for its unique-identifier attribute.",
            },
        ],
        note: None,
        repair: "Give the right dc:identifier the id that unique-identifier names, or change \
                 unique-identifier to the id it has.",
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
            "A colon is refused too. XML 1.0 allows it in a name, but the NCX uses namespaces, and \
             there an ID has none.",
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
              such a page anyway. A reading system or a shop need not.",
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
                quote: "all XHTML elements and attributes not contained in an Inline XML Island are drawn from the XHTML subset identified in this document",
            },
        ],
        note: Some("The EPUB 2 modules are listed in OPS 2.0.1, section 2.2.1."),
        repair: "Use an element the version has, or CSS for what is only appearance. If the book was \
                 written for HTML5, making it an EPUB 3 is often less work.",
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
        note: None,
        repair: "Remove the empty element if the book has another identifier. If it is the one \
                 unique-identifier names, give it a value, such as a new UUID.",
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
        ],
        note: Some(
            "The path in the message is the one the reference leads to, counted from the top of the \
             EPUB file. EPUB 2 has no sentence on references alone: its manifest has to list every \
             file of the book, and a file that is not there cannot be listed.",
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
        clauses: &[Clause {
            spec: EPUB33,
            section: "7.3",
            url: "https://www.w3.org/TR/epub-33/#sec-nav-def-model",
            quote: "MUST, in the case of the toc nav, landmarks nav and page-list nav, resolve to a top-level content document or fragment therein",
        }],
        note: Some(
            "The specifications say this of the EPUB 3 navigation document. For the other links, and \
             in EPUB 2, no clause says it in so many words, and the error follows epubcheck.",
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
              same way.",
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
        ],
        note: None,
        repair: "Write the character in its percent-encoded form: a space is %20. The file itself keeps \
                 its name.",
    },
];

/// The explanations for a message id (`RSC-007`) or a `rule` key. An id can
/// have several, one per kind of fault. Empty when there is none yet. Letter
/// case does not matter, and neither does `_` for `-` in an id.
pub fn explain(query: &str) -> Vec<&'static Explanation> {
    let q = query.trim();
    let id = q.replace('_', "-");
    EXPLANATIONS
        .iter()
        .filter(|e| {
            e.id.eq_ignore_ascii_case(&id) || e.rules.iter().any(|r| r.eq_ignore_ascii_case(q))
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
