//! Media Overlays (SMIL) checks. Deliberately scoped to the **EPUB Media
//! Overlays profile** of SMIL, not general SMIL 3.0 (which has ~40-50
//! elements across a dozen modules — animation, visual layout/regions,
//! non-audio media objects, content-control switching, linking, transition
//! effects — almost none of which EPUB Media Overlays uses). The profile
//! actually used is `smil`/`body`/`seq`/`par`/`text`/`audio` plus
//! `epub:textref`/`epub:type` and the `clipBegin`/`clipEnd` clock-value
//! grammar, so that's what's implemented here. Plain XML, so `roxmltree`
//! (via `ocf::parse_xml`) handles it directly — no new parser needed.

use crate::xmlext::XmlTokens;
use std::collections::{HashMap, HashSet};

use crate::ids::*;
use crate::opf::{is_external, nfc, resolve};
use crate::report::{Position, Report, Severity};
use crate::xmlext::NodeExt;

/// `(document path, fragment id)` pairs an overlay points at - one list for
/// `<text src>`, one for `epub:textref`. Named because the pair of them in a
/// return type is otherwise unreadable at the call site.
pub(crate) type Targets = Vec<(String, String)>;

/// What one pass over a media overlay collects for the caller.
///
/// Two lists rather than one because they answer different questions, and
/// one struct rather than two parameters because they are filled by the same
/// walk and a checker that has one always wants the other: `fragments` is
/// every `<text src>` that names a fragment, for the fragment-resolution and
/// target-kind checks; `srcs` is every `<text src>` target, for the
/// overlay-wiring checks, which do not care about fragments and were wrong
/// for a month because they read the first list.
#[derive(Default)]
pub(crate) struct TextLinks {
    pub fragments: Targets,
    pub srcs: Vec<String>,
    /// `--advisory`, carried down the walk for ADV-025.
    pub advisory: bool,
}

const CORE_AUDIO_TYPES: [&str; 2] = ["audio/mpeg", "audio/mp4"];
const EPUB_NS: &str = "http://www.idpf.org/2007/ops";
const SMIL_NS: &str = "http://www.w3.org/ns/SMIL";

/// Parses and checks one SMIL overlay document. Returns `(text_targets,
/// textref_targets)`: `text_targets` is the `(content-doc path, fragment
/// id)` pairs referenced by `<text src="...#id">` elements, which the
/// caller (`opf::check`) cross-references against the package manifest's
/// `media-overlay` attributes (MED-010/011/012/013); `textref_targets` is
/// the same shape for `<seq>`/`<par>` `epub:textref` attributes, which the
/// caller resolves against the target document's real ids (RSC-012, the
/// same shape as the NCX `<content src>` fragment check). Both need the
/// whole-package view (reading another file's DOM), so neither check can
/// finish here.
/// ADV-025 for a reference a lookup found only by percent-decoding it.
/// Media overlays are EPUB 3 only, so there is no EPUB 2 half here; see
/// `refspell.rs`.
#[allow(clippy::too_many_arguments)]
fn report_spelling(
    report: &mut Report,
    advisory: bool,
    name_index: &HashMap<String, String>,
    base_dir: &str,
    href: &str,
    key: &str,
    smil_path: &str,
    node: roxmltree::Node,
) {
    if let Some(entry) = name_index.get(key)
        && let Some(f) = crate::refspell::check(true, advisory, base_dir, href, entry)
    {
        report.push_node(f.id, f.severity, f.text, smil_path, node, f.rule, f.params);
    }
}

pub(crate) fn check(
    smil_xml: &str,
    smil_path: &str,
    base_dir: &str,
    name_index: &HashMap<String, String>,
    media_types: &HashMap<String, String>,
    advisory: bool,
    report: &mut Report,
) -> (Targets, Targets, Vec<String>) {
    let mut text = TextLinks {
        advisory,
        ..TextLinks::default()
    };
    let mut textref_targets = Vec::new();
    let doc = match crate::ocf::parse_xml(smil_xml) {
        Ok(doc) => doc,
        Err(e) => {
            // Same silence the NCX had: nothing else parses a Media Overlay,
            // so a malformed one used to disappear along with every check on
            // it, and the empty target lists returned here then made the
            // *content* side look consistent with it. A book could carry an
            // unparsable overlay and report clean.
            report.push_malformed_xml(
                RSC_016,
                Severity::Fatal,
                format!(
                    "media overlay is not well-formed XML: {}",
                    crate::ocf::parse_error_detail(smil_xml, &e, false)
                ),
                smil_path,
                &e,
                smil_xml,
                false,
                "smil.malformed_xml",
            );
            return (text.fragments, textref_targets, text.srcs);
        }
    };
    let root = doc.root_element();
    // 9.2.2.1: `version` is required on `smil` and "MUST have the value
    // "3.0"" (epub-test-books, `sec-smil-smil-elem/version-wrong`).
    if root.tag_name().name() == "smil" {
        match root.attr_no_ns("version") {
            Some("3.0") => {}
            Some(v) => report.push_node(
                RSC_005,
                Severity::Error,
                format!("value of attribute \"version\" is invalid: \"{v}\"; it must be \"3.0\""),
                smil_path,
                root,
                "smil.smil.invalid_version",
                vec![v.to_string()],
            ),
            None => report.push_node(
                RSC_005,
                Severity::Error,
                "element \"smil\" missing required attribute \"version\"",
                smil_path,
                root,
                "smil.smil.missing_version",
                Vec::new(),
            ),
        }
    }
    check_unique_ids(&doc, smil_path, report);
    // 9.2.2.2: the head container may only hold a <metadata> element (not
    // a bare <meta>, which must be wrapped in one).
    if let Some(head) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "head")
    {
        for child in head.children().filter(|n| n.is_element()) {
            if child.tag_name().name() == "meta" {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "element \"meta\" not allowed here (must be inside a \"metadata\" element)",
                    smil_path,
                    child,
                    "smil.head.bare_meta_not_allowed",
                    Vec::new(),
                );
            }
        }
    }
    if let Some(body) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "body")
    {
        check_container(
            body,
            smil_path,
            base_dir,
            name_index,
            media_types,
            report,
            &mut text,
        );
    }

    // 9.3.2.2: epub:textref on <body>/<seq> - a reference to the content
    // document (and usually a sectioning element in it) the container
    // narrates. Its fragment is resolved by the caller the same way NCX
    // <content src> fragments are (RSC-012).
    //
    // **epubcheck treats it exactly as a `<text src>`.** `OverlayHandler`
    // sends `body`/`seq` `epub:textref` and `text/@src` through the same
    // `processContentDocumentLink`: both register the document against this
    // overlay (MED-010/011/012/013) and both are `OVERLAY_TEXT_LINK`
    // references, so a target neither declared nor in the container is
    // RSC-007. We read it on `seq`/`par`, checked only its fragment, and
    // never counted it as referencing its document - so a textref to a
    // missing file said nothing, and a document the overlay reached only
    // through a textref drew MED-013. Probed against 5.4.0.
    for n in doc.descendants().filter(|n| {
        n.is_element()
            && matches!(n.tag_name().name(), "body" | "seq")
            && n.attribute((EPUB_NS, "textref")).is_some()
    }) {
        let textref = n.attribute((EPUB_NS, "textref")).unwrap();
        if is_external(textref) {
            continue;
        }
        report_leak(textref, base_dir, smil_path, n, "smil.textref", report);
        let (path_part, frag) = split_fragment(textref);
        let resolved_nfc = nfc(&resolve(base_dir, path_part));
        if !name_index.contains_key(&resolved_nfc) && !media_types.contains_key(&resolved_nfc) {
            report.push_node(
                RSC_007,
                Severity::Error,
                crate::opf::missing_target("", textref, &resolved_nfc),
                smil_path,
                n,
                "smil.textref.missing_resource",
                vec![textref.to_string()],
            );
            continue;
        }
        report_spelling(
            report,
            advisory,
            name_index,
            base_dir,
            textref,
            &resolved_nfc,
            smil_path,
            n,
        );
        text.srcs.push(resolved_nfc.clone());
        if let Some(frag) = frag
            && !frag.is_empty()
        {
            textref_targets.push((resolved_nfc, frag.to_string()));
        }
    }

    // 9.3.3: epub:type values must be in the default vocabulary unless
    // custom-prefixed (any token containing ':' - not validated against
    // the package's own declared epub:prefix mapping, same "prefixed =
    // always allowed" exemption already used for manifest item
    // properties, OPF-027).
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.attribute((EPUB_NS, "type")).is_some())
    {
        let value = n.attribute((EPUB_NS, "type")).unwrap();
        for token in value.xml_tokens() {
            if !token.contains(':') && !crate::ssv::is_default_vocab_type(token) {
                report.push_node(
                    OPF_088,
                    Severity::Usage,
                    format!("epub:type '{token}' is not a term of the EPUB structural semantics vocabulary; a term from another vocabulary needs a prefix"),
                    smil_path,
                    n,
                    "opf.content_document.epub_type_not_default_vocab",
                    vec![token.to_string()],
                );
            }
        }
    }

    (text.fragments, textref_targets, text.srcs)
}

/// Every manifest resource this overlay references, resolved and NFC-normalized.
///
/// **Deliberately separate from [`check`], because it answers a different
/// question**: `check` asks *is this overlay valid* and reports; this asks
/// *what does it point at* and reports nothing. They also run at different
/// times — OPF-097 needs the answer before the validation pass reaches the
/// overlays at all, which is exactly why the gap below existed.
///
/// A malformed overlay yields nothing here and is reported by `check`; a
/// second parse error would be the same finding twice.
///
/// The gap this closes: OPF-097 asked whether any *content document*
/// referenced a manifest item, and a Media Overlay is not one. So the audio
/// file of every media-overlay book — referenced only by its SMIL, exactly
/// as the format intends — was reported as unreferenced. 19 of W3C's 209
/// `epub-tests` publications tripped it, and no book on the shelf could:
/// none of them carries an overlay.
///
/// **Only `<audio src>`, and that is not an oversight — a `<text src>` does
/// NOT make its target a referenced resource.** epubcheck registers the two
/// under different reference types and asks OPF-097 of one of them:
/// `OverlayHandler.processAudioSrc` registers `Type.AUDIO`, while both
/// `<text src>` and `epub:textref` go through `processContentDocumentLink`
/// as `Type.OVERLAY_TEXT_LINK` — and `Reference.Type.isPublicationResourceReference`
/// lists AUDIO and not OVERLAY_TEXT_LINK, which is the exact predicate
/// `OPFChecker30`:177 filters the registry by. Collecting the text targets
/// here cost a usage finding on any resource an overlay points at and
/// nothing else does. Measured against 5.4.0 on the #1679 books: epubcheck
/// reports `USAGE(OPF-097)` on the CSS and on the HTML file, and we did not.
///
/// The narrowness is worth stating, because it is why nothing caught this:
/// a text link normally targets a spine document, and `item.isInSpine()`
/// exempts those before the reference question is asked at all.
///
/// This is the per-source shape fragment resolution has too: references are collected one *source* at a time here and per
/// *reference* in epubcheck, so each new source has to be added by hand and
/// nothing fails loudly when it is forgotten. Before adding a reference
/// kind, ask which per-source lists it must join — and which of them it must
/// stay out of.
/// One media overlay text link: a `<text src>`, or an `epub:textref` on
/// `<body>`/`<seq>`.
pub(crate) struct TextLink {
    /// Resolved, NFC-normalized container path.
    pub target: String,
    /// The fragment as written, if the link has one.
    pub fragment: Option<String>,
    /// The attribute value as written.
    pub src: String,
    /// Its place in [`text_link_nodes`]'s order, which is how
    /// [`text_link_positions`] finds it again.
    pub index: usize,
}

/// Every text link of an overlay, in element start order, with its value.
/// The one walk both [`text_links`] and [`text_link_positions`] use, so the
/// index one hands out is the node the other finds.
fn text_link_nodes<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
) -> impl Iterator<Item = (roxmltree::Node<'a, 'i>, &'a str)> {
    doc.descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| {
            let v = match n.tag_name().name() {
                "body" | "seq" => n.attribute((EPUB_NS, "textref")),
                "text" => n.attr_no_ns("src"),
                _ => None,
            };
            v.map(|v| (n, v))
        })
        .filter(|(_, v)| !is_external(v))
}

/// Positions and element paths for the text links at `wanted` indices.
///
/// Kept apart from [`text_links`] on purpose: `Position::of` counts lines
/// from the start of the document and `node_path` counts preceding siblings,
/// so taking both for every link is quadratic in a large overlay - one SMIL
/// file per book with thousands of `<text>` is the ordinary shape of an
/// audiobook. Only the links MED-015 reports need them.
pub(crate) fn text_link_positions(
    smil_xml: &str,
    wanted: &HashSet<usize>,
) -> HashMap<usize, (Position, crate::xmlext::NodePath)> {
    let Ok(doc) = crate::ocf::parse_xml(smil_xml) else {
        return HashMap::new();
    };
    text_link_nodes(&doc)
        .enumerate()
        .filter(|(i, _)| wanted.contains(i))
        .map(|(i, (n, _))| (i, (Position::of(n), crate::xmlext::node_path(n))))
        .collect()
}

/// The overlay's text links in the order epubcheck registers them: element
/// start order, so a `<body>`'s or `<seq>`'s `epub:textref` comes before the
/// `<text>` elements inside it. That order is what MED-015 walks.
///
/// Every `<text>` counts, including a second one in a `<par>` that the
/// grammar rejects: `OverlayHandler` registers each element it starts, and
/// the reading-order check sees them all.
pub(crate) fn text_links(smil_xml: &str, base_dir: &str) -> Vec<TextLink> {
    let Ok(doc) = crate::ocf::parse_xml(smil_xml) else {
        return Vec::new();
    };
    text_link_nodes(&doc)
        .enumerate()
        .map(|(index, (_, v))| {
            let (path_part, frag) = split_fragment(v);
            TextLink {
                target: nfc(&resolve(base_dir, path_part)),
                fragment: frag.map(str::to_string),
                src: v.to_string(),
                index,
            }
        })
        .collect()
}

pub(crate) fn resource_refs(smil_xml: &str, base_dir: &str) -> Vec<String> {
    let Ok(doc) = crate::ocf::parse_xml(smil_xml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut push = |v: &str| {
        // **Remote targets are returned too, unresolved.** They have no
        // container path, so `resolve` would produce nonsense; the caller
        // needs the href exactly as written, which is the key the manifest and
        // `remote_resource_refs` use. Dropping them here is what made a
        // media-overlay book's remote audio look unreferenced —
        // `package-remote-audio-in-overlays-missing-property-error` draws
        // OPF-097 from us and not from epubcheck, because the only thing
        // referencing that file is this SMIL.
        //
        // One walk, two outputs, deliberately: a second function mirroring
        // this one is exactly how the local half came to be missing a source
        // in the first place.
        if crate::opf::is_remote_url(v) {
            out.push(crate::url::trim_url(v).to_string());
            return;
        }
        if !is_external(v) {
            let (path_part, _) = split_fragment(v);
            if !path_part.is_empty() {
                out.push(nfc(&resolve(base_dir, path_part)));
            }
        }
    };
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "audio")
    {
        if let Some(src) = n.attr_no_ns("src") {
            push(src);
        }
    }
    out
}

/// Walks `<body>`/`<seq>`/`<par>` nesting. `<par>` may only contain
/// `<text>`/`<audio>`; `<seq>`/`<body>` may only contain `<seq>`/`<par>` —
/// confirmed against the corpus as RSC-005, not a dedicated MED code.
fn check_container(
    node: roxmltree::Node,
    smil_path: &str,
    base_dir: &str,
    name_index: &HashMap<String, String>,
    media_types: &HashMap<String, String>,
    report: &mut Report,
    text: &mut TextLinks,
) {
    let is_par = node.tag_name().name() == "par";
    // 9.2.2.5: "The seq element MUST contain an epub:textref attribute"
    // (epub-test-books, `sec-smil-seq-elem/seq-no-textref`).
    if node.tag_name().name() == "seq" && node.attribute((EPUB_NS, "textref")).is_none() {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"seq\" missing required attribute \"epub:textref\"",
            smil_path,
            node,
            "smil.seq.missing_textref",
            Vec::new(),
        );
    }
    // A <par> may contain at most one <text> child - confirmed the first
    // is processed normally and every one after it is RSC-005 "not
    // allowed here" instead. `audio` is "[0 or 1]" the same way (9.2.2.6;
    // epub-test-books, `sec-smil-par-elem/par-two-audio`).
    let mut text_seen = 0;
    let mut audio_seen = 0;
    // Whether a child of this container was reported: then its own
    // completeness says nothing new (a `text` loose in a `seq` is one
    // fault, not also a `seq` without a `par`), as epubcheck's fixture
    // `seq-with-direct-media-children-error` expects.
    let mut flagged = false;
    for child in node.children().filter(|n| n.is_element()) {
        match (is_par, child.tag_name().name()) {
            (false, "seq") | (false, "par") => {
                check_container(
                    child,
                    smil_path,
                    base_dir,
                    name_index,
                    media_types,
                    report,
                    text,
                );
            }
            (true, "text") => {
                text_seen += 1;
                if text_seen > 1 {
                    report.push_node(
                        RSC_005,
                        Severity::Error,
                        "element \"text\" not allowed here (a <par> may only contain one)",
                        smil_path,
                        child,
                        "smil.container.multiple_text_in_par",
                        Vec::new(),
                    );
                    flagged = true;
                } else {
                    check_text(
                        child,
                        smil_path,
                        base_dir,
                        name_index,
                        media_types,
                        report,
                        text,
                    );
                }
            }
            (true, "audio") => {
                audio_seen += 1;
                if audio_seen > 1 {
                    report.push_node(
                        RSC_005,
                        Severity::Error,
                        "element \"audio\" not allowed here (a <par> may only contain one)",
                        smil_path,
                        child,
                        "smil.container.multiple_audio_in_par",
                        Vec::new(),
                    );
                    flagged = true;
                } else {
                    check_audio(
                        child,
                        smil_path,
                        base_dir,
                        name_index,
                        media_types,
                        text.advisory,
                        report,
                    );
                }
            }
            (true, "seq") | (true, "par") => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "a <par> element must not contain a nested <seq>/<par>",
                    smil_path,
                    child,
                    "smil.container.nested_seq_or_par_in_par",
                    Vec::new(),
                );
                flagged = true;
            }
            (false, "text") | (false, "audio") => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    "media clips must be inside a <par> element",
                    smil_path,
                    child,
                    "smil.container.media_clip_outside_par",
                    Vec::new(),
                );
                flagged = true;
            }
            // 9.2.1: a Media Overlay Document "MUST be valid to the media
            // overlays schema", whose `body`, `seq` and `par` hold nothing
            // else (epub-test-books, `sec-overlay-req/unknown-element`). Only
            // a SMIL or unprefixed element: whether another namespace's may
            // sit here has not been measured, so that stays silent.
            (_, name) if child.tag_name().namespace().is_none_or(|ns| ns == SMIL_NS) => {
                report.push_node(
                    RSC_005,
                    Severity::Error,
                    format!("element \"{name}\" not allowed here"),
                    smil_path,
                    child,
                    "smil.container.unknown_element",
                    vec![name.to_string()],
                );
                flagged = true;
            }
            _ => {}
        }
    }
    // 9.2.2.4 and 9.2.2.5: a `body` or `seq` "MUST include at least one par
    // or seq"; 9.2.2.6: a `par` holds "text [exactly 1]", in any order with
    // its audio (epub-test-books, `sec-smil-body-elem/body-empty` and
    // `sec-smil-par-elem/par-no-text`). The container is the fault, so the
    // finding points at it.
    if flagged {
        return;
    }
    let has = |names: &[&str]| {
        node.children().any(|c| {
            c.is_element()
                && c.tag_name().namespace().is_none_or(|ns| ns == SMIL_NS)
                && names.contains(&c.tag_name().name())
        })
    };
    let name = node.tag_name().name();
    if is_par && text_seen == 0 {
        report.push_node(
            RSC_005,
            Severity::Error,
            "element \"par\" has no \"text\" child; a <par> must contain exactly one",
            smil_path,
            node,
            "smil.par.missing_text",
            Vec::new(),
        );
    } else if !is_par && !has(&["par", "seq"]) {
        report.push_node(
            RSC_005,
            Severity::Error,
            format!("element \"{name}\" holds no <par> or <seq>; it must contain at least one"),
            smil_path,
            node,
            "smil.container.no_par_or_seq",
            vec![name.to_string()],
        );
    }
}

/// 9.2.2: an `id` "MUST be unique within the document scope". Each holder
/// of a repeated id is reported, as in the package document
/// (epub-test-books, `sec-smil-par-elem/duplicate-id`).
fn check_unique_ids(doc: &roxmltree::Document, smil_path: &str, report: &mut Report) {
    let ids = || {
        doc.root_element()
            .descendants()
            .filter(|n| n.is_element())
            .filter_map(|n| {
                n.attributes()
                    .find(|a| a.namespace().is_none() && a.name() == "id")
                    .map(|a| (n, crate::xmlext::trim_xml_space(a.value())))
            })
    };
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (_, id) in ids() {
        *counts.entry(id).or_insert(0) += 1;
    }
    for (node, id) in ids() {
        if counts.get(id).is_some_and(|&c| c > 1) {
            report.push_node(
                RSC_005,
                Severity::Error,
                format!("duplicate id \"{id}\""),
                smil_path,
                node,
                "smil.ids.duplicate_id",
                vec![id.to_string()],
            );
        }
    }
}

/// RSC-026 for a `src` or `epub:textref` that is path-absolute or climbs out
/// of the container: each "MUST be a path-relative-scheme-less-URL string"
/// (9.2.2.5-8; epub-test-books, `sec-smil-text-elem/text-src-absolute`).
fn report_leak(
    value: &str,
    base_dir: &str,
    smil_path: &str,
    node: roxmltree::Node,
    site: &str,
    report: &mut Report,
) {
    if crate::opf::href_leaks_container_root(base_dir, value) {
        report.push_node(
            RSC_026,
            Severity::Error,
            format!("'{value}' leaks outside the container"),
            smil_path,
            node,
            match site {
                "smil.text" => "smil.text.leaks_container_root",
                "smil.audio" => "smil.audio.leaks_container_root",
                _ => "smil.textref.leaks_container_root",
            },
            vec![value.to_string()],
        );
    }
}

fn split_fragment(src: &str) -> (&str, Option<&str>) {
    match src.split_once('#') {
        Some((path, frag)) => (path, Some(frag)),
        None => (src, None),
    }
}

fn check_text(
    node: roxmltree::Node,
    smil_path: &str,
    base_dir: &str,
    name_index: &HashMap<String, String>,
    media_types: &HashMap<String, String>,
    report: &mut Report,
    text: &mut TextLinks,
) {
    let Some(src) = node.attr_no_ns("src") else {
        return;
    };
    if is_external(src) {
        return;
    }
    report_leak(src, base_dir, smil_path, node, "smil.text", report);
    let (path_part, frag) = split_fragment(src);
    let resolved = resolve(base_dir, path_part);
    let resolved_nfc = nfc(&resolved);
    // `media_types` is keyed by every manifest item, so it is the "declared"
    // half of the question: a declared item whose file is missing is RSC-001
    // at the manifest and nothing here, and the link is still registered.
    if !name_index.contains_key(&resolved_nfc) && !media_types.contains_key(&resolved_nfc) {
        // **RSC-007, not RSC-001.** epubcheck keeps the two apart: RSC-001 is
        // a *declared* publication resource that is not in the container,
        // RSC-007 is a **reference** to something that is neither declared
        // nor there (`checkUndeclaredReference`). A SMIL `src` is a
        // reference. Measured one book per site against 5.3.0, and the CSS
        // `url()` site next door already had it right - which is what makes
        // this a slip rather than a decision.
        report.push_node(
            RSC_007,
            Severity::Error,
            crate::opf::missing_target("", src, &resolved_nfc),
            smil_path,
            node,
            "smil.text.missing_resource",
            vec![src.to_string()],
        );
        return;
    }
    report_spelling(
        report,
        text.advisory,
        name_index,
        base_dir,
        src,
        &resolved_nfc,
        smil_path,
        node,
    );
    // **Two lists, because two questions.** `text_targets` answers "does
    // this fragment resolve, and to what kind of element", so it holds only
    // the targets that *have* a fragment. `text_srcs` answers "may an
    // overlay point here at all" (RSC-010), which is about the target's
    // media type and has nothing to do with fragments — a `<text
    // src="orphan.css"/>` is the whole case and carries none.
    text.srcs.push(resolved_nfc.clone());
    if let Some(f) = frag {
        check_fragment_scheme(path_part, f, smil_path, node, report);
        text.fragments.push((resolved_nfc, f.to_string()));
    }
}

/// A media-overlay `<text>` target's fragment is expected to be a plain id
/// on XHTML targets, or a plain id / the SVG `svgView(...)` view-fragment
/// form on SVG targets. `xpointer(...)`-style scheme-based fragments on
/// XHTML (confirmed via the real corpus fixture
/// `mediaoverlays-textref-fragment-schemebased-warning`) and anything else
/// on SVG (confirmed via `mediaoverlays-textref-svg-fragment-invalid-warning`,
/// e.g. `#box=0,0,50,50`) are warned about, not hard errors.
fn check_fragment_scheme(
    path_part: &str,
    frag: &str,
    smil_path: &str,
    node: roxmltree::Node,
    report: &mut Report,
) {
    let lower = path_part.to_ascii_lowercase();
    if lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm") {
        if frag.contains('(') {
            report.push_full(
                MED_017,
                Severity::Warning,
                format!("scheme-based fragment '{frag}' should be a plain id"),
                smil_path,
                Position::of(node),
                "smil.text.scheme_fragment",
                vec![frag.to_string()],
            );
        }
    } else if lower.ends_with(".svg") {
        let is_plain_id = !frag.contains(['(', '=', ',']);
        let is_svg_view = frag.starts_with("svgView(");
        if !is_plain_id && !is_svg_view {
            report.push_full(
                MED_018,
                Severity::Warning,
                format!("invalid SVG fragment identifier '{frag}'"),
                smil_path,
                Position::of(node),
                "smil.text.invalid_svg_fragment",
                vec![frag.to_string()],
            );
        }
    }
}

fn check_audio(
    node: roxmltree::Node,
    smil_path: &str,
    base_dir: &str,
    name_index: &HashMap<String, String>,
    media_types: &HashMap<String, String>,
    advisory: bool,
    report: &mut Report,
) {
    let Some(src) = node.attr_no_ns("src") else {
        return;
    };
    if is_external(src) {
        return;
    }
    report_leak(src, base_dir, smil_path, node, "smil.audio", report);
    let (path_part, frag) = split_fragment(src);
    if frag.is_some() {
        report.push_full(
            MED_014,
            Severity::Error,
            format!("audio 'src' has a URL fragment '{src}' (use clipBegin/clipEnd instead)"),
            smil_path,
            Position::of(node),
            "smil.audio.src_fragment",
            vec![src.to_string()],
        );
    }
    let resolved = resolve(base_dir, path_part);
    let resolved_nfc = nfc(&resolved);
    // Declared but missing is RSC-001 at the manifest only, as for `<text>`.
    if !name_index.contains_key(&resolved_nfc) && !media_types.contains_key(&resolved_nfc) {
        report.push_node(
            RSC_007,
            Severity::Error,
            crate::opf::missing_target("", src, &resolved_nfc),
            smil_path,
            node,
            "smil.audio.missing_resource",
            vec![src.to_string()],
        );
    } else {
        report_spelling(
            report,
            advisory,
            name_index,
            base_dir,
            src,
            &resolved_nfc,
            smil_path,
            node,
        );
        if let Some(media_type) = media_types.get(&resolved_nfc)
            && !CORE_AUDIO_TYPES.contains(&media_type.as_str())
        {
            report.push_full(
                MED_005,
                Severity::Error,
                format!("audio resource '{src}' is not a Core Media Type ({media_type})"),
                smil_path,
                Position::of(node),
                "smil.audio.not_core_media_type",
                vec![src.to_string(), media_type.to_string()],
            );
        }
    }

    for attr_name in ["clipBegin", "clipEnd"] {
        if let Some(v) = node.attr_no_ns(attr_name)
            && parse_clock_value(v).is_none()
        {
            report.push_node(
                RSC_005,
                Severity::Error,
                format!("{attr_name} value '{v}' is not a valid SMIL clock value"),
                smil_path,
                node,
                "smil.audio.invalid_clock_value",
                vec![attr_name.to_string(), v.to_string()],
            );
        }
    }
    // A missing `clipBegin` is 0 (`OverlayHandler.checkTime`), so
    // `clipEnd="0"` alone is MED-009, as on epubcheck's own
    // `clip-times-equal-error` fixture; a missing `clipEnd` plays to the end
    // and compares with nothing.
    let begin = match node.attr_no_ns("clipBegin") {
        Some(v) => parse_clock_value(v),
        None => Some(0.0),
    };
    let end = node.attr_no_ns("clipEnd").and_then(parse_clock_value);
    if let (Some(b), Some(e)) = (begin, end) {
        if b > e {
            report.push_full(
                MED_008,
                Severity::Error,
                "clipBegin is after clipEnd",
                smil_path,
                Position::of(node),
                "smil.audio.clip_begin_after_end",
                vec![],
            );
        } else if b == e {
            report.push_full(
                MED_009,
                Severity::Error,
                "clipBegin equals clipEnd",
                smil_path,
                Position::of(node),
                "smil.audio.clip_begin_equals_end",
                vec![],
            );
        }
    }
}

/// Parses a SMIL clock-value (`clipBegin`/`clipEnd`) into seconds, per the
/// three grammar forms below. `None` means the syntax itself doesn't match
/// any of them — the caller doesn't report that here; malformed clock-value
/// *syntax* is RSC-005 territory (confirmed against the real corpus), kept
/// separate from the begin-vs-end *comparison* (MED-008/009), which only
/// applies once both sides did parse.
pub(crate) fn parse_clock_value(s: &str) -> Option<f64> {
    let s = crate::xmlext::trim_xml_space(s);
    parse_full_clock(s)
        .or_else(|| parse_partial_clock(s))
        .or_else(|| parse_timecount(s))
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Splits an optional ".Fraction" suffix off a numeric string, returning
/// the integer part and the fractional value to add (0.0 if absent).
fn split_fraction(s: &str) -> Option<(&str, f64)> {
    match s.split_once('.') {
        Some((int_part, frac)) => {
            if !all_digits(frac) {
                return None;
            }
            let frac_val: f64 = format!("0.{frac}").parse().ok()?;
            Some((int_part, frac_val))
        }
        None => Some((s, 0.0)),
    }
}

// Full-clock-value ::= Hours ":" Minutes ":" Seconds ("." Fraction)?
// Minutes/Seconds are exactly 2 digits, 00-59; Hours is unbounded.
fn parse_full_clock(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    let [hours, minutes, sec_and_frac] = parts.as_slice() else {
        return None;
    };
    if !all_digits(hours) || minutes.len() != 2 || !all_digits(minutes) {
        return None;
    }
    let (seconds, frac) = split_fraction(sec_and_frac)?;
    if seconds.len() != 2 || !all_digits(seconds) {
        return None;
    }
    let h: f64 = hours.parse().ok()?;
    let m: f64 = minutes.parse().ok()?;
    let sec: f64 = seconds.parse().ok()?;
    if m > 59.0 || sec > 59.0 {
        return None;
    }
    Some(h * 3600.0 + m * 60.0 + sec + frac)
}

// Partial-clock-value ::= Minutes ":" Seconds ("." Fraction)?
// Minutes/Seconds are exactly 2 digits, 00-59 (same constraint as full-clock).
fn parse_partial_clock(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    let [minutes, sec_and_frac] = parts.as_slice() else {
        return None;
    };
    if minutes.len() != 2 || !all_digits(minutes) {
        return None;
    }
    let (seconds, frac) = split_fraction(sec_and_frac)?;
    if seconds.len() != 2 || !all_digits(seconds) {
        return None;
    }
    let m: f64 = minutes.parse().ok()?;
    let sec: f64 = seconds.parse().ok()?;
    if m > 59.0 || sec > 59.0 {
        return None;
    }
    Some(m * 60.0 + sec + frac)
}

// Timecount-value ::= Timecount ("." Fraction)? Metric?
// Metric ::= "h" | "min" | "s" | "ms" ; no metric defaults to seconds.
// Longer suffixes must be checked before shorter ones that are also their
// suffix ("ms" before "s", "min" before nothing else colliding) or e.g.
// "10ms" would be misread as "10m" + trailing "s".
fn parse_timecount(s: &str) -> Option<f64> {
    const METRICS: [(&str, f64); 4] = [("ms", 0.001), ("min", 60.0), ("h", 3600.0), ("s", 1.0)];
    let (num_part, multiplier) = METRICS
        .iter()
        .find_map(|(suffix, mult)| s.strip_suffix(suffix).map(|n| (n, *mult)))
        .unwrap_or((s, 1.0));
    let (int_part, frac) = split_fraction(num_part)?;
    if !all_digits(int_part) {
        return None;
    }
    let n: f64 = int_part.parse().ok()?;
    Some((n + frac) * multiplier)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx(paths: &[&str]) -> HashMap<String, String> {
        paths
            .iter()
            .map(|p| (p.to_string(), p.to_string()))
            .collect()
    }

    fn run(
        smil: &str,
        name_index: &HashMap<String, String>,
        media_types: &HashMap<String, String>,
    ) -> (Vec<&'static str>, Vec<(String, String)>) {
        let mut report = Report::new();
        let (targets, _textref_targets, _srcs) = check(
            smil,
            "content.smil",
            "OEBPS",
            name_index,
            media_types,
            false,
            &mut report,
        );
        (report.messages.iter().map(|m| m.id).collect(), targets)
    }

    /// The NCX's silence, in the other file only one place parses. A
    /// malformed overlay used to return empty target lists without a word,
    /// and empty lists happen to look exactly like an overlay that is
    /// consistent with its content documents - so the failure propagated as
    /// agreement rather than as an error.
    #[test]
    fn malformed_overlay_is_reported_rather_than_skipped() {
        let (ids, targets) = run(
            r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0"><body></bodyX></smil>"#,
            &idx(&[]),
            &HashMap::new(),
        );
        assert_eq!(ids, vec![crate::ids::RSC_016], "got {ids:?}");
        assert!(targets.is_empty());
    }

    #[test]
    fn clean_overlay_no_findings() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body>
                <par id="par1">
                    <text src="chapter1.xhtml#t1"/>
                    <audio src="chapter1.mp3" clipBegin="0s" clipEnd="10s"/>
                </par>
            </body>
        </smil>"#;
        let names = idx(&["OEBPS/chapter1.xhtml", "OEBPS/chapter1.mp3"]);
        let mut types = HashMap::new();
        types.insert("OEBPS/chapter1.mp3".to_string(), "audio/mpeg".to_string());
        let (findings, targets) = run(smil, &names, &types);
        assert!(findings.is_empty());
        assert_eq!(
            targets,
            vec![("OEBPS/chapter1.xhtml".to_string(), "t1".to_string())]
        );
    }

    #[test]
    fn seq_with_direct_media_children() {
        // The real corpus scenario for this exact shape (text + audio both
        // directly under <seq>) expects RSC-005 reported *twice*, once per
        // offending child - not deduplicated per container.
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
            <body>
                <seq id="seq1" epub:textref="chapter1.xhtml">
                    <text src="chapter1.xhtml#t1"/>
                    <audio src="chapter1.mp3" clipBegin="0s" clipEnd="10s"/>
                </seq>
            </body>
        </smil>"#;
        let names = idx(&["OEBPS/chapter1.xhtml", "OEBPS/chapter1.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![RSC_005, RSC_005]);
    }

    /// The six epub-test-books media overlay sets, one shape each, and the
    /// clean overlay above as the control.
    #[test]
    fn the_overlay_schema_rules() {
        let names = idx(&["OEBPS/chapter1.xhtml", "OEBPS/chapter1.mp3"]);
        let mut types = HashMap::new();
        types.insert("OEBPS/chapter1.mp3".to_string(), "audio/mpeg".to_string());
        let rules = |version: &str, body: &str| -> Vec<(&'static str, &'static str)> {
            let smil = format!(
                r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" {version}><body>{body}</body></smil>"#
            );
            let mut report = Report::new();
            check(
                &smil,
                "content.smil",
                "OEBPS",
                &names,
                &types,
                false,
                &mut report,
            );
            report
                .messages
                .iter()
                .map(|m| (m.id, m.rule.unwrap_or_default()))
                .collect()
        };
        let v = r#"version="3.0""#;
        let text = r#"<text src="chapter1.xhtml#t1"/>"#;
        let audio = r#"<audio src="chapter1.mp3" clipEnd="3s"/>"#;
        let par = |inner: &str| format!(r#"<par id="p1">{inner}</par>"#);
        assert!(rules(v, &par(&format!("{text}{audio}"))).is_empty());
        assert_eq!(
            rules(v, &par(&format!(r#"{text}{audio}<img src="x"/>"#))),
            [(RSC_005, "smil.container.unknown_element")]
        );
        assert_eq!(
            rules(r#"version="3.1""#, &par(text)),
            [(RSC_005, "smil.smil.invalid_version")]
        );
        assert_eq!(
            rules("", &par(text)),
            [(RSC_005, "smil.smil.missing_version")]
        );
        assert_eq!(
            rules(v, &format!(r#"<seq id="s1">{}</seq>"#, par(text))),
            [(RSC_005, "smil.seq.missing_textref")]
        );
        assert_eq!(
            rules(v, &par(&format!("{text}{audio}{audio}"))),
            [(RSC_005, "smil.container.multiple_audio_in_par")]
        );
        assert_eq!(
            rules(v, &format!("{}{}", par(text), par(text))),
            [
                (RSC_005, "smil.ids.duplicate_id"),
                (RSC_005, "smil.ids.duplicate_id")
            ]
        );
        assert_eq!(
            rules(v, &par(r#"<text src="/OEBPS/chapter1.xhtml#t1"/>"#)),
            [(RSC_026, "smil.text.leaks_container_root")]
        );
        // Another namespace's element is left alone: not measured.
        assert!(rules(v, &par(&format!(r#"{text}<x:y xmlns:x="urn:x"/>"#))).is_empty());
        // 9.2.2.4: body-empty; 9.2.2.5: the same for a seq.
        assert_eq!(rules(v, ""), [(RSC_005, "smil.container.no_par_or_seq")]);
        assert_eq!(
            rules(v, r#"<seq id="s1" epub:textref="chapter1.xhtml"/>"#),
            [(RSC_005, "smil.container.no_par_or_seq")]
        );
        // 9.2.2.6: par-no-text, and "in any order" lets audio come first.
        assert_eq!(
            rules(
                v,
                &format!(
                    "{}{}",
                    par(audio),
                    r#"<par id="p2">"#.to_owned() + text + "</par>"
                )
            ),
            [(RSC_005, "smil.par.missing_text")]
        );
        assert!(rules(v, &par(&format!("{audio}{text}"))).is_empty());
    }

    #[test]
    fn par_with_seq_child() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body>
                <par id="par1">
                    <text src="chapter1.xhtml#t1"/>
                    <audio src="chapter1.mp3" clipBegin="0s" clipEnd="10s"/>
                    <seq id="seq1">
                        <par>
                            <text src="chapter1.xhtml#t2"/>
                            <audio src="chapter1.mp3" clipBegin="10s" clipEnd="15s"/>
                        </par>
                    </seq>
                </par>
            </body>
        </smil>"#;
        let names = idx(&["OEBPS/chapter1.xhtml", "OEBPS/chapter1.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![RSC_005]);
    }

    #[test]
    fn audio_src_with_fragment() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3#frag" clipBegin="0s" clipEnd="1s"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(findings.contains(&MED_014));
    }

    #[test]
    fn non_core_audio_media_type() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.wav"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.wav"]);
        let mut types = HashMap::new();
        types.insert("OEBPS/c.wav".to_string(), "audio/wav".to_string());
        let (findings, _) = run(smil, &names, &types);
        assert!(findings.contains(&MED_005));
    }

    #[test]
    fn clip_begin_after_end() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3" clipBegin="10s" clipEnd="5s"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(findings.contains(&MED_008));
    }

    #[test]
    fn clip_begin_equals_end() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3" clipBegin="5s" clipEnd="5s"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(findings.contains(&MED_009));
    }

    /// A missing `clipBegin` is 0; a missing `clipEnd` compares with nothing.
    #[test]
    fn a_missing_clip_begin_is_zero() {
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let med = |audio: &str| {
            let smil = format!(
                r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/>{audio}</par></body>
        </smil>"#
            );
            let (findings, _) = run(&smil, &names, &HashMap::new());
            findings
                .into_iter()
                .filter(|id| *id == MED_008 || *id == MED_009)
                .collect::<Vec<_>>()
        };
        assert_eq!(med(r#"<audio src="c.mp3" clipEnd="0"/>"#), [MED_009]);
        assert_eq!(med(r#"<audio src="c.mp3" clipEnd="00:00:00"/>"#), [MED_009]);
        assert!(med(r#"<audio src="c.mp3" clipEnd="1s"/>"#).is_empty());
        assert!(med(r#"<audio src="c.mp3" clipBegin="1s"/>"#).is_empty());
    }

    #[test]
    fn missing_text_and_audio_resources() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="missing.xhtml#t"/><audio src="missing.mp3" clipBegin="0s" clipEnd="1s"/></par></body>
        </smil>"#;
        let (findings, _) = run(smil, &HashMap::new(), &HashMap::new());
        // **RSC-007, not RSC-001** - this assertion carried the wrong id for
        // as long as the sites did. epubcheck separates them: RSC-001 is a
        // *declared* publication resource missing from the container, RSC-007
        // is a **reference** to something that is not there, and a SMIL `src`
        // is a reference. Measured one book per site against 5.3.0; the CSS
        // `url()` site already used RSC-007, which is what showed this was a
        // slip rather than a decision.
        assert_eq!(findings, vec![RSC_007, RSC_007]);
    }

    #[test]
    fn xpointer_fragment_on_xhtml_warns() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#xpointer(id('c01'))"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(findings.contains(&MED_017));
    }

    #[test]
    fn invalid_svg_fragment_warns() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.svg#box=0,0,50,50"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.svg", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(findings.contains(&MED_018));
    }

    #[test]
    fn svg_view_fragment_is_valid() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.svg#svgView(viewBox(0,200,1000,1000))"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.svg", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(!findings.contains(&MED_018));
    }

    #[test]
    fn plain_id_fragment_is_valid() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#c01"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(!findings.contains(&MED_017));
        assert!(!findings.contains(&MED_018));
    }

    #[test]
    fn clock_value_parsing() {
        assert_eq!(parse_clock_value("10s"), Some(10.0));
        assert_eq!(parse_clock_value("1min"), Some(60.0));
        assert_eq!(parse_clock_value("500ms"), Some(0.5));
        assert_eq!(parse_clock_value("1h"), Some(3600.0));
        assert_eq!(parse_clock_value("5"), Some(5.0));
        assert_eq!(parse_clock_value("00:10.500"), Some(10.5));
        assert_eq!(parse_clock_value("00:00:10.500"), Some(10.5));
        assert_eq!(parse_clock_value("01:02:03"), Some(3723.0));
    }

    #[test]
    fn clock_value_syntax_errors_from_the_real_corpus() {
        // "0:00:60.000" - seconds out of range (00-59)
        assert_eq!(parse_clock_value("0:00:60.000"), None);
        // "0:200:00.000" - minutes must be exactly 2 digits
        assert_eq!(parse_clock_value("0:200:00.000"), None);
        // "10m" - "m" isn't a valid metric (must be "min")
        assert_eq!(parse_clock_value("10m"), None);
        // "100:00.000" - partial-clock minutes must be exactly 2 digits
        assert_eq!(parse_clock_value("100:00.000"), None);
        // ".5s" - timecount requires at least one digit before the fraction
        assert_eq!(parse_clock_value(".5s"), None);
        // "00:00:10.999ms" - mixes full-clock and timecount syntax
        assert_eq!(parse_clock_value("00:00:10.999ms"), None);
    }

    #[test]
    fn invalid_clock_value_syntax_reports_rsc005() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3" clipBegin="10m" clipEnd="0:00:60.000"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![RSC_005, RSC_005]);
    }

    #[test]
    fn bare_meta_in_head_reports_rsc005() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <head><meta name="foo" content="bar"/></head>
            <body><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![RSC_005]);
    }

    #[test]
    fn par_with_two_text_children_reports_rsc005_once() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0">
            <body><par id="p"><text src="c.xhtml#t1"/><text src="c.xhtml#t2"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, targets) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![RSC_005]);
        assert_eq!(targets.len(), 1);
    }

    #[test]
    fn textref_fragment_is_collected() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
            <body><seq epub:textref="c.xhtml#sec1"><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3"/></par></seq></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let mut report = Report::new();
        let (_targets, textref_targets, _srcs) = check(
            smil,
            "content.smil",
            "OEBPS",
            &names,
            &HashMap::new(),
            false,
            &mut report,
        );
        assert_eq!(
            textref_targets,
            vec![("OEBPS/c.xhtml".to_string(), "sec1".to_string())]
        );
    }

    #[test]
    fn unknown_epubtype_reports_usage() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
            <body epub:type="chapter unknown"><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert_eq!(findings, vec![OPF_088]);
    }

    #[test]
    fn unknown_epubtype_reports_position_of_the_offending_element() {
        // The `<body epub:type="chapter unknown">` element is on line 2 -
        // the finding's position must point there, not just carry a bare
        // file path (the whole reason `Position` was added: issue #1).
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
            <body epub:type="chapter unknown"><par id="p"><text src="c.xhtml#t"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let mut report = Report::new();
        check(
            smil,
            "content.smil",
            "OEBPS",
            &names,
            &HashMap::new(),
            false,
            &mut report,
        );
        let finding = report
            .messages
            .iter()
            .find(|m| m.id == OPF_088)
            .expect("expected an OPF-088 finding");
        let position = finding.position.expect("expected a position");
        assert_eq!(position.line, 2);
    }

    #[test]
    fn custom_prefixed_epubtype_is_allowed() {
        let smil = r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
            <body epub:type="aside my:sidebar"><par id="p" epub:type="my:title"><text src="c.xhtml#t"/><audio src="c.mp3"/></par></body>
        </smil>"#;
        let names = idx(&["OEBPS/c.xhtml", "OEBPS/c.mp3"]);
        let (findings, _) = run(smil, &names, &HashMap::new());
        assert!(!findings.contains(&OPF_088));
    }
}
