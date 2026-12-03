//! Derivative-based RELAX NG validation (James Clark's algorithm), driven over
//! a `roxmltree` document. We compute the derivative of the start pattern with
//! respect to the XML event stream; the document is valid iff the final pattern
//! is `nullable`.
//!
//! Recursion: a [`Grammar`] keeps named definitions in `defs`, and `Pattern::Ref`
//! points into them *without inlining*, so recursive content models terminate
//! naturally (recursion in a valid RNG is always guarded by an `element`, whose
//! content is only expanded on the next start-tag event). `nullable` and
//! `startTagOpenDeriv` are **memoized at `Ref` boundaries** (the reused nodes),
//! which both bounds the work and guards against pathological unguarded cycles.
//!
//! Patterns are hash-consed (`pattern::intern`), so a pattern's address is its
//! identity, and the per-event derivatives are memoized on it: a start tag by
//! `(pattern, name)`, an attribute by `(pattern, name, value mask)`, the close
//! of a start tag by pattern. Elements of one kind reach the same interned
//! pattern, so after the first one the attribute model is looked up rather
//! than rebuilt; that took a 4 MiB attribute-heavy document from 17 s to 1 s
//! (2026-09-23). Not yet done: XSD facets.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::pattern::*;

/// A loaded schema: a start pattern plus the definitions `Ref` indexes into.
pub struct Grammar {
    pub start: Pat,
    pub defs: Vec<Pat>,
    /// Accept HTML **custom elements** - any element in the XHTML namespace
    /// whose local name contains a hyphen - wherever the grammar allows a
    /// `<span>`. Off by default; only the EPUB 3 XHTML content-document
    /// grammar turns it on.
    ///
    /// It has to live here rather than in the schema because **no RELAX NG
    /// name class can say "any name containing a hyphen"**. epubcheck cannot
    /// express it either: its `PreprocessingDefaultHandler` *rewrites* such
    /// elements into a private namespace before validating, so that its
    /// grammar's `element c:*` can match them. This flag is the same
    /// admission, made in one line instead of a rewriting pass.
    ///
    /// **The name rule is epubcheck's, verbatim, not HTML's.**
    /// `HTMLUtils.isCustomElement` is `Namespaces.XHTML.equals(namespace) &&
    /// name.contains("-")` and nothing more - it does not apply HTML's
    /// `PotentialCustomElementName` production, so a leading digit, an
    /// uppercase letter and the reserved hyphenated names (`annotation-xml`,
    /// `font-face`) all pass. Coding to the specification instead would
    /// invent errors on documents epubcheck accepts.
    ///
    /// **`<span>` is the position test because epubcheck adds custom elements
    /// to `common.elem.flow` and `common.elem.phrasing`, and to nothing
    /// else.** `span` is admitted by exactly those two, and in this grammar
    /// `flowChoice` includes `phrasingChoice`, so the single name settles
    /// both. Measured against 5.3.0: accepted in `<body>` and inside `<p>`,
    /// rejected in `<head>` and as a child of `<ul>`, rejected without a
    /// hyphen (`<mywidget>`), and rejected in EPUB 2 even with one ("not
    /// allowed *anywhere*" there - `schema/20` has no web-components module).
    pub custom_elements: bool,
    /// OPS 2.0.1 § 2.6.3 Inline XML Islands, for the EPUB 2 XHTML grammar
    /// only: the grammar a `switch` in the OPS namespace is checked against
    /// (Appendix B), after which the switch is **transparent** - its
    /// `default`'s children are validated as the children of the switch's
    /// parent, in its place. `None` everywhere else.
    ///
    /// This lives here rather than in the schema for the same reason as
    /// `custom_elements`: § 2.6.3.1.3 defines validity as "replacing all
    /// switch elements with the content of their child default elements
    /// yields a valid document", and that is a rewrite of the document, not
    /// a content model. epubcheck does the rewrite with NVDL (`ops20.nvdl`
    /// unwraps the switch and attaches `default`'s children to the parent).
    /// Modelling it in RELAX NG took one switch define per parent and still
    /// could not stand in for `thead`, mix row-group kinds, or see that an
    /// empty `default` leaves its parent empty.
    pub ops_switch: Option<Box<Grammar>>,
    /// The EPUB version an XHTML content-document grammar stands for, written
    /// in the message when an element or attribute is allowed nowhere in it:
    /// `attribute "start" is not allowed on "ol" in EPUB 2`. Without it the
    /// message read as a rule of HTML's, which allows `start`. `None` for
    /// every other grammar.
    pub edition: Option<&'static str>,
}

impl Grammar {
    /// A grammar with no named definitions (for API-built patterns).
    pub fn single(start: Pat) -> Self {
        Self {
            start,
            defs: Vec::new(),
            custom_elements: false,
            ops_switch: None,
            edition: None,
        }
    }
}

/// The XHTML namespace, for the custom-element rule above.
const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";

/// A parent's children as the content model sees them: as written, or with
/// OPS switches unwrapped (see `Env::island_children`).
enum Kids<'d, 'i> {
    Plain(roxmltree::Children<'d, 'i>),
    Flat(std::vec::IntoIter<roxmltree::Node<'d, 'i>>),
}

impl<'d, 'i> Iterator for Kids<'d, 'i> {
    type Item = roxmltree::Node<'d, 'i>;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Kids::Plain(c) => c.next(),
            Kids::Flat(v) => v.next(),
        }
    }
}

/// Is `n` the OPS-namespace element `local` (`switch`, `default`)?
fn is_ops(n: roxmltree::Node, local: &str) -> bool {
    n.is_element()
        && n.tag_name().name() == local
        && n.tag_name().namespace() == Some("http://www.idpf.org/2007/ops")
}

/// Is this text run whitespace RELAX NG may ignore? XML whitespace only: a
/// NO-BREAK SPACE is text, and Jing reports `<ul>&#160;<li>` as text where
/// none is allowed.
fn is_ws(s: &str) -> bool {
    s.chars().all(crate::xmlext::is_xml_space)
}

/// Does this name class name `{ns}local` *outright*?
///
/// Deliberately not `NameClass::contains`, which is the wrong question here.
/// `contains` answers "would this class accept the name", so every wildcard
/// (`anyName`, `nsName`, and the `except` forms) answers yes - and the XHTML
/// grammar has wildcards, for foreign subtrees. Asking `contains` when
/// resolving an element's own model reported that the grammar has a model for
/// `<center>` and `<font>`, elements it deliberately defines nowhere, and the
/// wildcard's content model is not theirs.
fn names_exactly(nc: &NameClass, ns: &str, local: &str) -> bool {
    match nc {
        NameClass::Name { ns: n, local: l } => n == ns && l == local,
        NameClass::Choice(a, b) => names_exactly(a, ns, local) || names_exactly(b, ns, local),
        NameClass::AnyName
        | NameClass::AnyNameExcept(_)
        | NameClass::NsName { .. }
        | NameClass::NsNameExcept { .. } => false,
    }
}

/// `applyAfter f p` — replace each `after(p1, k)` continuation `k` inside `p`
/// with `after(p1, f(k))`, distributing over choice. (No `Ref` appears here:
/// it only runs on `startTagOpenDeriv` results, which are after/choice/empty.)
fn apply_after<F: Fn(Pat) -> Pat>(p: &Pat, f: &F) -> Pat {
    match &**p {
        Pattern::After(p1, k) => after(p1.clone(), f(k.clone())),
        Pattern::Choice(a, b) => choice(apply_after(a, f), apply_after(b, f)),
        _ => not_allowed(),
    }
}

/// A memo keyed by a pattern's address (plus whatever else the question
/// needs). The pattern itself rides in the value, so the address cannot be
/// freed and handed to a different pattern while the entry exists.
type PatMemo<K, V> = RefCell<HashMap<K, (Pat, V), FastHash>>;

struct Env<'a> {
    defs: &'a [Pat],
    start: Pat,
    nullable_memo: RefCell<HashMap<usize, bool>>,
    nullable_busy: RefCell<HashSet<usize>>,
    open_memo: RefCell<HashMap<(usize, String, String), Pat>>,
    open_busy: RefCell<HashSet<usize>>,
    /// Every `Element` pattern reachable from `start`, built on first use.
    /// Only consulted after a rejection, so a valid document never pays for it.
    elem_pool: RefCell<Option<Vec<Pat>>>,
    elem_memo: RefCell<HashMap<(String, String), Option<Pat>>>,
    /// See `Grammar::custom_elements`.
    custom_elements: bool,
    /// See `Grammar::ops_switch`.
    ops_switch: Option<&'a Grammar>,
    /// See `Grammar::edition`.
    edition: Option<&'static str>,
    /// A small id for each attribute name seen, so [`Env::may_carry`] can key
    /// its memo on `(pattern, name)` without hashing two strings per node.
    attr_ids: RefCell<HashMap<String, HashMap<String, u32, FastHash>, FastHash>>,
    /// [`Env::may_carry`]'s answers, keyed by pattern address, attribute id
    /// and whether `After`'s continuation counts. The pattern itself is kept
    /// in the value so the address cannot be freed and reused while the
    /// memo holds it.
    carry_memo: PatMemo<(usize, u32, bool), bool>,
    carry_busy: RefCell<HashSet<usize>>,
    /// How many `Ref` cycles [`Env::may_carry`] has cut. A walk that sees it
    /// rise below it memoizes nothing, since a cut answer is provisional.
    carry_cuts: std::cell::Cell<usize>,
    /// [`Env::start_tag_close_deriv`]'s results by pattern address, with the
    /// pattern kept alive in the value for the same reason as `carry_memo`.
    close_memo: PatMemo<usize, Pat>,
    /// [`Env::text_deriv_top`]'s results for patterns [`Env::text_sensitive`]
    /// clears, by pattern address, the pattern kept alive as above.
    text_memo: PatMemo<usize, Pat>,
    /// [`Env::text_sensitive`]'s answers, with its cycle guard and cut count
    /// working as [`Env::may_carry`]'s do.
    sens_memo: PatMemo<usize, bool>,
    sens_busy: RefCell<HashSet<usize>>,
    sens_cuts: std::cell::Cell<usize>,
    /// [`Env::attr_contents`]'s answers by `(pattern, attribute id)`.
    contents_memo: PatMemo<(usize, u32), Rc<Vec<Pat>>>,
    contents_busy: RefCell<HashSet<usize>>,
    /// Set when [`Env::attr_contents`] cut a `Ref` cycle; `att_deriv` then
    /// takes the unmemoized path, which needs no such list.
    contents_cut: std::cell::Cell<bool>,
    /// `att_deriv` results by `(pattern, attribute id, value mask)`; see
    /// [`Env::att_deriv`].
    deriv_memo: PatMemo<(usize, u32, u64), Pat>,
    /// [`Env::start_tag_open`]'s results by `(pattern, element name id)`.
    open_top_memo: PatMemo<(usize, u32), Pat>,
    /// When set, the namespaces the document is validated in: an element in
    /// any other namespace is skipped with its whole content, and a
    /// namespaced attribute in any other namespace is skipped, as if neither
    /// were written. See [`validate_node_report_in_namespaces`].
    keep_ns: Option<&'a [&'a str]>,
}

impl<'a> Env<'a> {
    fn new(defs: &'a [Pat], start: Pat, custom_elements: bool) -> Self {
        Self {
            defs,
            start,
            custom_elements,
            ops_switch: None,
            edition: None,
            nullable_memo: RefCell::new(HashMap::new()),
            nullable_busy: RefCell::new(HashSet::new()),
            open_memo: RefCell::new(HashMap::new()),
            open_busy: RefCell::new(HashSet::new()),
            elem_pool: RefCell::new(None),
            elem_memo: RefCell::new(HashMap::new()),
            attr_ids: RefCell::new(HashMap::default()),
            carry_memo: RefCell::new(HashMap::default()),
            carry_busy: RefCell::new(HashSet::new()),
            carry_cuts: std::cell::Cell::new(0),
            close_memo: RefCell::new(HashMap::default()),
            text_memo: RefCell::new(HashMap::default()),
            sens_memo: RefCell::new(HashMap::default()),
            sens_busy: RefCell::new(HashSet::new()),
            sens_cuts: std::cell::Cell::new(0),
            contents_memo: RefCell::new(HashMap::default()),
            contents_busy: RefCell::new(HashSet::new()),
            contents_cut: std::cell::Cell::new(false),
            deriv_memo: RefCell::new(HashMap::default()),
            open_top_memo: RefCell::new(HashMap::default()),
            keep_ns: None,
        }
    }

    /// Whether `ns` is removed before validation (only with `keep_ns`).
    /// No namespace is never removed: it is the host vocabulary's own for
    /// attributes and is not "another namespace" for either.
    fn is_removed_ns(&self, ns: &str) -> bool {
        self.keep_ns
            .is_some_and(|keep| !ns.is_empty() && !keep.contains(&ns))
    }

    fn attr_id(&self, ns: &str, local: &str) -> u32 {
        // Called for every attribute of every element, and nearly always a
        // hit: look up by `&str` first, so a hit allocates nothing and does
        // not total the table. It used to build the namespace `String` and
        // sum every inner map on each call, through SipHash (issue #137).
        if let Some(&id) = self.attr_ids.borrow().get(ns).and_then(|m| m.get(local)) {
            return id;
        }
        let mut ids = self.attr_ids.borrow_mut();
        let next = ids.values().map(HashMap::len).sum::<usize>() as u32;
        ids.entry(ns.to_string())
            .or_default()
            .insert(local.to_string(), next);
        next
    }

    /// Whether `p` holds an `Attribute` whose name class admits `ns:local`,
    /// reached the way [`Env::att_deriv`] reaches one: through the
    /// compositors and `Ref`s, never into an `Element`, and through only the
    /// first half of an `After` unless `after_rest` is set (which is how
    /// [`Env::attr_name_allowed`] walks).
    ///
    /// When this is false, `att_deriv(p)` is `NotAllowed` whatever the value:
    /// every leaf is, and `choice`, `group`, `interleave`, `after` and
    /// `one_or_more` all keep `NotAllowed`. So `att_deriv` can stop there
    /// instead of rebuilding the whole attribute model once per attribute,
    /// which it did: XHTML's global attributes are one long interleave, and
    /// walking all of it for every attribute of every element was ~80% of
    /// validation time on attribute-heavy content.
    ///
    /// A `Ref` met again while it is still being walked answers true, which
    /// only costs pruning, never a result, and nothing computed above that
    /// cut is memoized. A grammar cannot get there anyway: RELAX NG only lets a
    /// definition recur through an `element`, and this never enters one.
    fn may_carry(&self, p: &Pat, ns: &str, local: &str, id: u32, after_rest: bool) -> bool {
        let key = (Rc::as_ptr(p) as usize, id, after_rest);
        if let Some((_, hit)) = self.carry_memo.borrow().get(&key) {
            return *hit;
        }
        let cuts = self.carry_cuts.get();
        let r = match &**p {
            Pattern::Attribute(nc, _) => nc.contains(ns, local),
            Pattern::Choice(a, b) | Pattern::Group(a, b) | Pattern::Interleave(a, b) => {
                self.may_carry(a, ns, local, id, after_rest)
                    || self.may_carry(b, ns, local, id, after_rest)
            }
            Pattern::After(a, b) => {
                self.may_carry(a, ns, local, id, after_rest)
                    || (after_rest && self.may_carry(b, ns, local, id, after_rest))
            }
            Pattern::OneOrMore(a) => self.may_carry(a, ns, local, id, after_rest),
            Pattern::Ref(i) => {
                if !self.carry_busy.borrow_mut().insert(*i) {
                    self.carry_cuts.set(self.carry_cuts.get() + 1);
                    true
                } else {
                    let r = self.may_carry(&self.defs[*i], ns, local, id, after_rest);
                    self.carry_busy.borrow_mut().remove(i);
                    r
                }
            }
            _ => false,
        };
        if self.carry_cuts.get() == cuts {
            self.carry_memo.borrow_mut().insert(key, (p.clone(), r));
        }
        r
    }

    /// The grammar's own model for an element of this name, or `None` if the
    /// grammar does not define one anywhere reachable — epubcheck's "not
    /// allowed *anywhere*" as against "not allowed *here*".
    ///
    /// Reachability from `start` is the point, not a flat scan of `defs`:
    /// `xhtml.rng` holds both versions' grammars in one file and defines `span` twice
    /// (EPUB 3 phrasing content at one site, `epub2Inline` at another), so a
    /// flat scan would hand the EPUB 2 branch the EPUB 3 model and quietly
    /// accept HTML5 content inside a rejected EPUB 2 element.
    fn element_model(&self, ns: &str, local: &str) -> Option<Pat> {
        let key = (ns.to_string(), local.to_string());
        if let Some(hit) = self.elem_memo.borrow().get(&key) {
            return hit.clone();
        }
        if self.elem_pool.borrow().is_none() {
            let mut pool = Vec::new();
            self.collect_elements(&self.start.clone(), &mut pool, &mut HashSet::new());
            *self.elem_pool.borrow_mut() = Some(pool);
        }
        let found = self
            .elem_pool
            .borrow()
            .as_ref()
            .expect("just populated")
            .iter()
            .filter(|p| match &***p {
                Pattern::Element(nc, _) => names_exactly(nc, ns, local),
                _ => false,
            })
            .cloned()
            .reduce(choice);
        self.elem_memo.borrow_mut().insert(key, found.clone());
        found
    }

    /// See [`Scope`]. Only XHTML elements, and never a custom element, whose
    /// name the grammar cannot hold.
    fn element_scope(&self, node: roxmltree::Node) -> Scope {
        let name = node.tag_name();
        match self.edition {
            Some(edition)
                if name.namespace() == Some(XHTML_NS)
                    && !(self.custom_elements && name.name().contains('-'))
                    && self.element_model(XHTML_NS, name.name()).is_none() =>
            {
                Scope::Edition(edition)
            }
            _ => Scope::Here,
        }
    }

    /// See [`Scope`].
    fn attribute_scope(&self, node: roxmltree::Node, ns: &str, local: &str) -> Scope {
        let name = node.tag_name();
        let el_ns = name.namespace().unwrap_or("");
        match self.element_model(el_ns, name.name()) {
            Some(model) if !self.attr_in_element(&model, ns, local) => match self.edition {
                Some(edition) if el_ns == XHTML_NS => Scope::Edition(edition),
                _ => Scope::Element,
            },
            _ => Scope::Here,
        }
    }

    /// Whether any of the `Element` definitions in `model` (a choice of them,
    /// as [`Env::element_model`] returns) admits the attribute.
    fn attr_in_element(&self, model: &Pat, ns: &str, local: &str) -> bool {
        match &**model {
            Pattern::Choice(a, b) => {
                self.attr_in_element(a, ns, local) || self.attr_in_element(b, ns, local)
            }
            Pattern::Element(_, content) => self.name_allowed(content, ns, local),
            _ => true,
        }
    }

    /// What a rejected value had to be, as a phrase that follows "it must be".
    /// `None` unless every alternative the grammar offers here can be named:
    /// "must be X" has to be true, and a partial list is not.
    fn value_requirement(&self, p: &Pat, ns: &str, local: &str, value: &str) -> Option<String> {
        self.contents_cut.set(false);
        let contents = self.attr_contents(p, ns, local, self.attr_id(ns, local));
        // A value some branch accepts was refused for another reason.
        if self.contents_cut.get() || contents.iter().any(|c| self.value_match(c, value)) {
            return None;
        }
        let (mut phrases, mut literals) = (Vec::new(), Vec::new());
        for c in contents.iter() {
            self.value_alternatives(c, value, &mut phrases, &mut literals)?;
        }
        if literals.len() > MAX_LITERALS {
            return None;
        }
        phrases.extend(literals);
        match phrases.as_slice() {
            [] => None,
            [only] => Some(only.clone()),
            // A phrase with a comma of its own needs one before the "or".
            [rest @ .., last] => {
                let comma = if phrases.iter().any(|p| p.contains(',')) {
                    ","
                } else {
                    ""
                };
                Some(format!("{}{comma} or {last}", rest.join(", ")))
            }
        }
    }

    /// Add the alternatives in one attribute content pattern; `None` when one
    /// of them has no phrase.
    fn value_alternatives(
        &self,
        p: &Pat,
        value: &str,
        phrases: &mut Vec<String>,
        literals: &mut Vec<String>,
    ) -> Option<()> {
        let (list, phrase) = match &**p {
            Pattern::Choice(a, b) => {
                self.value_alternatives(a, value, phrases, literals)?;
                return self.value_alternatives(b, value, phrases, literals);
            }
            Pattern::Ref(i) => {
                return self.value_alternatives(&self.defs[*i], value, phrases, literals);
            }
            Pattern::Data(d) => (phrases, d.requirement(value)?),
            Pattern::Value(_, v) if v.is_empty() => (literals, "empty".to_string()),
            Pattern::Value(_, v) => (literals, format!("\"{v}\"")),
            _ => return None,
        };
        if !list.contains(&phrase) {
            list.push(phrase);
        }
        Some(())
    }

    /// Whether the grammar declares any element *by name* in `ns`.
    ///
    /// `AnyName`/`AnyNameExcept` deliberately do not count. Those are the
    /// opaque-foreign-content escape hatch (`schemas/xhtml.rng`'s
    /// `foreignContent`), not a declaration; counting them would make every
    /// namespace "declared" and this predicate always true.
    fn namespace_is_declared(&self, ns: &str) -> bool {
        if self.elem_pool.borrow().is_none() {
            let mut pool = Vec::new();
            self.collect_elements(&self.start.clone(), &mut pool, &mut HashSet::new());
            *self.elem_pool.borrow_mut() = Some(pool);
        }
        fn names_ns(nc: &NameClass, ns: &str) -> bool {
            match nc {
                NameClass::Name { ns: n, .. } | NameClass::NsName { ns: n } => n == ns,
                NameClass::NsNameExcept { ns: n, .. } => n == ns,
                NameClass::Choice(a, b) => names_ns(a, ns) || names_ns(b, ns),
                NameClass::AnyName | NameClass::AnyNameExcept(_) => false,
            }
        }
        self.elem_pool
            .borrow()
            .as_ref()
            .expect("just populated")
            .iter()
            .any(|p| match &**p {
                Pattern::Element(nc, _) => names_ns(nc, ns),
                _ => false,
            })
    }

    fn collect_elements(&self, p: &Pat, out: &mut Vec<Pat>, visited: &mut HashSet<usize>) {
        match &**p {
            Pattern::Element(_, content) => {
                out.push(p.clone());
                self.collect_elements(content, out, visited);
            }
            Pattern::Choice(a, b)
            | Pattern::Interleave(a, b)
            | Pattern::Group(a, b)
            | Pattern::After(a, b) => {
                self.collect_elements(a, out, visited);
                self.collect_elements(b, out, visited);
            }
            Pattern::OneOrMore(a) | Pattern::List(a) | Pattern::Attribute(_, a) => {
                self.collect_elements(a, out, visited)
            }
            Pattern::Ref(i) if visited.insert(*i) => {
                self.collect_elements(&self.defs[*i], out, visited)
            }
            _ => {}
        }
    }

    fn nullable(&self, p: &Pat) -> bool {
        match &**p {
            Pattern::Empty | Pattern::Text => true,
            Pattern::Choice(a, b) => self.nullable(a) || self.nullable(b),
            Pattern::Group(a, b) | Pattern::Interleave(a, b) => {
                self.nullable(a) && self.nullable(b)
            }
            Pattern::OneOrMore(a) => self.nullable(a),
            Pattern::Ref(i) => {
                let i = *i;
                if let Some(v) = self.nullable_memo.borrow().get(&i) {
                    return *v;
                }
                if self.nullable_busy.borrow().contains(&i) {
                    return false; // unguarded cycle → least fixpoint
                }
                self.nullable_busy.borrow_mut().insert(i);
                let v = self.nullable(&self.defs[i]);
                self.nullable_busy.borrow_mut().remove(&i);
                self.nullable_memo.borrow_mut().insert(i, v);
                v
            }
            _ => false,
        }
    }

    /// The distinct local names an element could legally start with at this
    /// point in the pattern - the pattern's first-set, restricted to names
    /// concrete enough to name in a message.
    ///
    /// Walked the same way as `nullable`: a `Group` contributes its second
    /// half only when its first half is nullable (an optional prefix lets a
    /// later element start), a `Choice` contributes both, and a `Ref` is
    /// followed once (a `visited` guard breaks recursive grammars). This is
    /// what turns "element X is not allowed here" into "…; expected one of
    /// li" - the set is collected at the point the offending element was
    /// rejected, so it is exactly what would have been accepted instead.
    ///
    /// **`After` is the exception, and treating it like `Group` was a bug.**
    /// `After(content, rest)` means "we are inside an element whose remaining
    /// content must match `content`, and `rest` applies once its end tag is
    /// seen" - so `rest` is the *parent's* continuation and nothing in it can
    /// appear at this position. Descending into it whenever `content` was
    /// nullable pulled the whole outer vocabulary in: inside `<ol>`, whose
    /// model is the nullable `zeroOrMore(li)`, the set became `li` plus every
    /// element that may follow `</ol>`. Past `MAX_SUGGESTED` the tail is
    /// dropped entirely, so the visible symptom was not a wrong suggestion
    /// but **no suggestion at all**. `<ol>` now says `expected "li"` and
    /// `<table>` names its six children, both matching epubcheck.
    ///
    /// **Worth almost nothing on real books, and that was measured rather
    /// than assumed** - two builds over the 146-book shelf differ by **2
    /// findings out of 8190**. The leak only bites where a small-model
    /// container holds a misplaced child; real books misplace blocks inside
    /// `<p>`, a phrasing position whose first-set is legitimately larger than
    /// `MAX_SUGGESTED` and is capped for that reason, not this one. A first
    /// guess that 118 tail-less findings on one book were this bug was wrong
    /// on both count and cause.
    ///
    /// It is fixed because the set was *wrong*, not because it was costly.
    /// The same conflation had already caused one real defect: a position
    /// test written against this set read "phrasing is allowed here" inside
    /// `<ul>` and wrongly accepted a custom element there. That one is now
    /// asked of the pattern directly (see `children_deriv`); this removes the
    /// trap rather than the next instance of it.
    fn expected_names(&self, p: &Pat, out: &mut Vec<String>, visited: &mut HashSet<usize>) {
        match &**p {
            Pattern::Element(nc, _) => {
                let mut locals = Vec::new();
                nc.concrete_locals(&mut locals);
                for l in locals {
                    if !out.iter().any(|e| e == l) {
                        out.push(l.to_string());
                    }
                }
            }
            Pattern::Choice(a, b) | Pattern::Interleave(a, b) => {
                self.expected_names(a, out, visited);
                self.expected_names(b, out, visited);
            }
            Pattern::Group(a, b) => {
                self.expected_names(a, out, visited);
                if self.nullable(a) {
                    self.expected_names(b, out, visited);
                }
            }
            // Never the continuation: it is only reachable past this
            // element's end tag. See the doc comment.
            Pattern::After(a, _) => self.expected_names(a, out, visited),
            Pattern::OneOrMore(a) => self.expected_names(a, out, visited),
            Pattern::Ref(i) if visited.insert(*i) => {
                self.expected_names(&self.defs[*i], out, visited);
            }
            // Text/Data/Value/Attribute/Empty/NotAllowed name no element.
            _ => {}
        }
    }

    /// The element names this pattern still *requires* before it can end, in
    /// the order it requires them — the complement of [`expected_names`],
    /// which answers "what would have been accepted here" and therefore
    /// includes every optional continuation as well.
    ///
    /// Used for the "incomplete content" message: `<navMap></navMap>` has a
    /// first-set of `navInfo`, `navLabel`, `navPoint` (the first two being
    /// `zeroOrMore`), and naming all three tells the author nothing about
    /// what is actually missing. epubcheck names `navPoint`, and so should
    /// we. The caller takes the first name — in an ordered `Group` that is
    /// the one that must come next, which is also the one epubcheck reports.
    ///
    /// Conservative by construction: a nullable sub-pattern requires nothing,
    /// and a `Choice` requires only what *both* branches do, so a genuinely
    /// ambiguous model yields an empty set and the message keeps its old
    /// wording rather than guessing.
    fn required_names(&self, p: &Pat, out: &mut Vec<String>, visited: &mut HashSet<usize>) {
        if self.nullable(p) {
            return;
        }
        match &**p {
            Pattern::Element(nc, _) => {
                let mut locals = Vec::new();
                nc.concrete_locals(&mut locals);
                for l in locals {
                    if !out.iter().any(|e| e == l) {
                        out.push(l.to_string());
                    }
                }
            }
            // Order matters: `a` before `b` is what makes the first name the
            // one that must come next.
            Pattern::Group(a, b) | Pattern::Interleave(a, b) => {
                self.required_names(a, out, visited);
                self.required_names(b, out, visited);
            }
            Pattern::Choice(a, b) => {
                // Only what holds down *either* road. Collected separately and
                // intersected, keeping `a`'s order.
                let (mut na, mut nb) = (Vec::new(), Vec::new());
                self.required_names(a, &mut na, &mut visited.clone());
                self.required_names(b, &mut nb, visited);
                for n in na.into_iter().filter(|n| nb.contains(n)) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            // The continuation past this element's end tag is the parent's,
            // never required *here* - the same distinction `expected_names`
            // documents at length.
            Pattern::After(a, _) => self.required_names(a, out, visited),
            Pattern::OneOrMore(a) => self.required_names(a, out, visited),
            Pattern::Ref(i) if visited.insert(*i) => {
                self.required_names(&self.defs[*i], out, visited);
            }
            _ => {}
        }
    }

    /// The attribute names still demanded when the start tag closed.
    ///
    /// The same walk as `required_names`, matching `Attribute` instead of
    /// `Element`: an `Attribute` pattern is never nullable, so the
    /// early-return on a nullable pattern is what makes "nothing is
    /// required" the common answer. `Choice` intersects, so an element that
    /// may satisfy its model two ways names only what both roads demand.
    fn required_attribute_names(
        &self,
        p: &Pat,
        out: &mut Vec<String>,
        visited: &mut HashSet<usize>,
    ) {
        if self.nullable(p) {
            return;
        }
        match &**p {
            Pattern::Attribute(nc, _) => {
                let mut locals = Vec::new();
                nc.concrete_locals(&mut locals);
                for l in locals {
                    if !out.iter().any(|e| e == l) {
                        out.push(l.to_string());
                    }
                }
            }
            Pattern::Group(a, b) | Pattern::Interleave(a, b) => {
                self.required_attribute_names(a, out, visited);
                self.required_attribute_names(b, out, visited);
            }
            Pattern::Choice(a, b) => {
                let (mut na, mut nb) = (Vec::new(), Vec::new());
                self.required_attribute_names(a, &mut na, &mut visited.clone());
                self.required_attribute_names(b, &mut nb, visited);
                for n in na.into_iter().filter(|n| nb.contains(n)) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            // The continuation past the end tag belongs to the parent; an
            // attribute cannot be required *here* from there.
            Pattern::After(a, _) => self.required_attribute_names(a, out, visited),
            Pattern::OneOrMore(a) => self.required_attribute_names(a, out, visited),
            Pattern::Ref(i) if visited.insert(*i) => {
                self.required_attribute_names(&self.defs[*i], out, visited);
            }
            _ => {}
        }
    }

    /// [`Env::text_deriv`] for a whole text run or value, memoized where the
    /// answer cannot depend on the text.
    ///
    /// `text_deriv` reads `s` only at `Value`, `Data` and `List`; every other
    /// leaf gives `text()` or `notAllowed` whatever the text says, and
    /// `nullable` never looks at it. So when none of the three is reachable
    /// the derivative is a function of the pattern alone - which is the
    /// ordinary case, mixed content in a paragraph - and the same interned
    /// pattern comes back for every text run inside it. It was rebuilt each
    /// time: 15% of the run on the slowest shelf book, a play of many short
    /// lines (see #137).
    ///
    /// **A memo, not an early return**, like `start_tag_close_deriv`: a hit
    /// returns the very pattern the full walk built, so everything after it
    /// walks what it walked before.
    fn text_deriv_top(&self, p: &Pat, s: &str) -> Pat {
        if self.text_sensitive(p) {
            return self.text_deriv(p, s);
        }
        let key = Rc::as_ptr(p) as usize;
        if let Some((_, hit)) = self.text_memo.borrow().get(&key) {
            return hit.clone();
        }
        let r = self.text_deriv(p, s);
        self.text_memo
            .borrow_mut()
            .insert(key, (p.clone(), r.clone()));
        r
    }

    /// Whether [`Env::text_deriv`] could read the text anywhere in `p`: a
    /// `Value`, `Data` or `List` reachable the way it walks. Deliberately
    /// wider than that walk - both halves of a `Group`, not only when the
    /// first is nullable - so it can only err towards "sensitive", which
    /// costs the memo and never the answer. `Element` and `Attribute` are
    /// leaves to `text_deriv` and are leaves here.
    fn text_sensitive(&self, p: &Pat) -> bool {
        let key = Rc::as_ptr(p) as usize;
        if let Some((_, hit)) = self.sens_memo.borrow().get(&key) {
            return *hit;
        }
        let cuts = self.sens_cuts.get();
        let r = match &**p {
            Pattern::Value(..) | Pattern::Data(_) | Pattern::List(_) => true,
            Pattern::Choice(a, b) | Pattern::Group(a, b) | Pattern::Interleave(a, b) => {
                self.text_sensitive(a) || self.text_sensitive(b)
            }
            Pattern::After(a, _) | Pattern::OneOrMore(a) => self.text_sensitive(a),
            Pattern::Ref(i) => {
                if !self.sens_busy.borrow_mut().insert(*i) {
                    // A cycle that never crosses an element; cut it as
                    // "sensitive", and memoize nothing that depended on it.
                    self.sens_cuts.set(self.sens_cuts.get() + 1);
                    true
                } else {
                    let r = self.text_sensitive(&self.defs[*i]);
                    self.sens_busy.borrow_mut().remove(i);
                    r
                }
            }
            _ => false,
        };
        if self.sens_cuts.get() == cuts {
            self.sens_memo.borrow_mut().insert(key, (p.clone(), r));
        }
        r
    }

    fn text_deriv(&self, p: &Pat, s: &str) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(self.text_deriv(a, s), self.text_deriv(b, s)),
            Pattern::Interleave(a, b) => choice(
                interleave(self.text_deriv(a, s), b.clone()),
                interleave(a.clone(), self.text_deriv(b, s)),
            ),
            Pattern::Group(a, b) => {
                let p1 = group(self.text_deriv(a, s), b.clone());
                if self.nullable(a) {
                    choice(p1, self.text_deriv(b, s))
                } else {
                    p1
                }
            }
            Pattern::After(a, b) => after(self.text_deriv(a, s), b.clone()),
            Pattern::OneOrMore(a) => group(
                self.text_deriv(a, s),
                choice(one_or_more(a.clone()), empty()),
            ),
            Pattern::Text => text(),
            Pattern::Value(dt, v) => {
                if dt.equal(v, s) {
                    empty()
                } else {
                    not_allowed()
                }
            }
            Pattern::Data(dt) => {
                if dt.allows(s) {
                    empty()
                } else {
                    not_allowed()
                }
            }
            Pattern::List(inner) => {
                let mut cur = inner.clone();
                // A list splits on XML whitespace only, as Jing does.
                for tok in s
                    .split(crate::xmlext::is_xml_space)
                    .filter(|t| !t.is_empty())
                {
                    cur = self.text_deriv(&cur, tok);
                }
                if self.nullable(&cur) {
                    empty()
                } else {
                    not_allowed()
                }
            }
            Pattern::Ref(i) => self.text_deriv(&self.defs[*i], s),
            _ => not_allowed(),
        }
    }

    /// [`Env::start_tag_open_deriv`] for a child's start tag, memoized on the
    /// whole pattern. The inner walk memoizes only at `Ref`s, so the
    /// compositors above them were rebuilt for every child; but a parent's
    /// remaining content settles on one interned pattern after a few
    /// siblings, so a run of `<p>`s asked the same question each time. The
    /// name gets an id from the same table as attribute names; the two never
    /// share a memo, so sharing ids is harmless.
    fn start_tag_open(&self, p: &Pat, ns: &str, local: &str) -> Pat {
        let key = (Rc::as_ptr(p) as usize, self.attr_id(ns, local));
        if let Some((_, hit)) = self.open_top_memo.borrow().get(&key) {
            return hit.clone();
        }
        let r = self.start_tag_open_deriv(p, ns, local);
        self.open_top_memo
            .borrow_mut()
            .insert(key, (p.clone(), r.clone()));
        r
    }

    fn start_tag_open_deriv(&self, p: &Pat, ns: &str, local: &str) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(
                self.start_tag_open_deriv(a, ns, local),
                self.start_tag_open_deriv(b, ns, local),
            ),
            Pattern::Element(nc, content) => {
                if nc.contains(ns, local) {
                    after(content.clone(), empty())
                } else {
                    not_allowed()
                }
            }
            Pattern::Interleave(a, b) => {
                let b2 = b.clone();
                let a2 = a.clone();
                choice(
                    apply_after(&self.start_tag_open_deriv(a, ns, local), &|k| {
                        interleave(k, b2.clone())
                    }),
                    apply_after(&self.start_tag_open_deriv(b, ns, local), &|k| {
                        interleave(a2.clone(), k)
                    }),
                )
            }
            Pattern::Group(a, b) => {
                let b2 = b.clone();
                let x = apply_after(&self.start_tag_open_deriv(a, ns, local), &|k| {
                    group(k, b2.clone())
                });
                if self.nullable(a) {
                    choice(x, self.start_tag_open_deriv(b, ns, local))
                } else {
                    x
                }
            }
            Pattern::OneOrMore(a) => {
                let a2 = a.clone();
                apply_after(&self.start_tag_open_deriv(a, ns, local), &|k| {
                    group(k, choice(one_or_more(a2.clone()), empty()))
                })
            }
            Pattern::After(a, b) => {
                let b2 = b.clone();
                apply_after(&self.start_tag_open_deriv(a, ns, local), &|k| {
                    after(k, b2.clone())
                })
            }
            Pattern::Ref(i) => {
                let i = *i;
                let key = (i, ns.to_string(), local.to_string());
                if let Some(p) = self.open_memo.borrow().get(&key) {
                    return p.clone();
                }
                if self.open_busy.borrow().contains(&i) {
                    return not_allowed();
                }
                self.open_busy.borrow_mut().insert(i);
                let r = self.start_tag_open_deriv(&self.defs[i], ns, local);
                self.open_busy.borrow_mut().remove(&i);
                self.open_memo.borrow_mut().insert(key, r.clone());
                r
            }
            _ => not_allowed(),
        }
    }

    /// Jing's `startTagOpenRecoverDeriv`: where the element would be allowed
    /// if required content ahead of it were skipped. A `Group`'s second half
    /// is reachable whether or not the first is nullable; everything else
    /// derives as `start_tag_open_deriv` does. Only asked after the plain
    /// derivative has failed, to tell "not allowed yet; missing required
    /// element X" (the element is in the model, out of order) from "not
    /// allowed here".
    fn start_tag_open_recover(&self, p: &Pat, ns: &str, local: &str) -> Pat {
        self.start_tag_open_recover_in(p, ns, local, &mut HashSet::new())
    }

    fn start_tag_open_recover_in(
        &self,
        p: &Pat,
        ns: &str,
        local: &str,
        busy: &mut HashSet<usize>,
    ) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(
                self.start_tag_open_recover_in(a, ns, local, busy),
                self.start_tag_open_recover_in(b, ns, local, busy),
            ),
            Pattern::Group(a, b) => {
                let b2 = b.clone();
                let x = apply_after(&self.start_tag_open_recover_in(a, ns, local, busy), &|k| {
                    group(k, b2.clone())
                });
                choice(x, self.start_tag_open_recover_in(b, ns, local, busy))
            }
            Pattern::Interleave(a, b) => {
                let b2 = b.clone();
                let a2 = a.clone();
                choice(
                    apply_after(&self.start_tag_open_recover_in(a, ns, local, busy), &|k| {
                        interleave(k, b2.clone())
                    }),
                    apply_after(&self.start_tag_open_recover_in(b, ns, local, busy), &|k| {
                        interleave(a2.clone(), k)
                    }),
                )
            }
            Pattern::OneOrMore(a) => {
                let a2 = a.clone();
                apply_after(&self.start_tag_open_recover_in(a, ns, local, busy), &|k| {
                    group(k, choice(one_or_more(a2.clone()), empty()))
                })
            }
            Pattern::After(a, b) => {
                let b2 = b.clone();
                apply_after(&self.start_tag_open_recover_in(a, ns, local, busy), &|k| {
                    after(k, b2.clone())
                })
            }
            Pattern::Ref(i) => {
                if !busy.insert(*i) {
                    return not_allowed();
                }
                let r = self.start_tag_open_recover_in(&self.defs[*i], ns, local, busy);
                busy.remove(i);
                r
            }
            _ => self.start_tag_open_deriv(p, ns, local),
        }
    }

    fn value_match(&self, p: &Pat, s: &str) -> bool {
        (self.nullable(p) && is_ws(s)) || self.nullable(&self.text_deriv_top(p, s))
    }

    /// The derivative of `p` by one attribute, memoized.
    ///
    /// The value reaches the result only through `value_match` at the
    /// `Attribute` leaves whose name class admits the name. So the leaves'
    /// content patterns are listed once per `(pattern, name)`, the value is
    /// matched against each, and the answers form a mask: two values with
    /// the same mask (every `id="…"` that is a valid ID) derive to the same
    /// pattern, and the second one is a lookup. Elements of one kind reach
    /// the same interned pattern here, so after the first element each
    /// attribute costs a lookup rather than a rebuild of the attribute model.
    fn att_deriv(&self, p: &Pat, ns: &str, local: &str, val: &str) -> Pat {
        let id = self.attr_id(ns, local);
        self.contents_cut.set(false);
        let contents = self.attr_contents(p, ns, local, id);
        if self.contents_cut.get() || contents.len() > 64 {
            return self.att_deriv_id(p, ns, local, id, &|c| self.value_match(c, val));
        }
        let mask = contents
            .iter()
            .enumerate()
            .filter(|(_, c)| self.value_match(c, val))
            .fold(0u64, |m, (i, _)| m | (1 << i));
        let key = (Rc::as_ptr(p) as usize, id, mask);
        if let Some((_, hit)) = self.deriv_memo.borrow().get(&key) {
            return hit.clone();
        }
        let matches = |c: &Pat| {
            contents
                .iter()
                .position(|x| Rc::ptr_eq(x, c))
                .is_some_and(|i| mask & (1 << i) != 0)
        };
        let r = self.att_deriv_id(p, ns, local, id, &matches);
        self.deriv_memo
            .borrow_mut()
            .insert(key, (p.clone(), r.clone()));
        r
    }

    /// The content patterns of the `Attribute` leaves in `p` that admit
    /// `ns:local`, reached as [`Env::att_deriv_id`] reaches them, each once.
    fn attr_contents(&self, p: &Pat, ns: &str, local: &str, id: u32) -> Rc<Vec<Pat>> {
        let key = (Rc::as_ptr(p) as usize, id);
        if let Some((_, hit)) = self.contents_memo.borrow().get(&key) {
            return hit.clone();
        }
        if !self.may_carry(p, ns, local, id, false) {
            return Rc::new(Vec::new());
        }
        let union = |a: Rc<Vec<Pat>>, b: Rc<Vec<Pat>>| {
            let mut v = (*a).clone();
            for c in b.iter() {
                if !v.iter().any(|x| Rc::ptr_eq(x, c)) {
                    v.push(c.clone());
                }
            }
            Rc::new(v)
        };
        let r = match &**p {
            Pattern::Attribute(nc, content) if nc.contains(ns, local) => {
                Rc::new(vec![content.clone()])
            }
            Pattern::Choice(a, b) | Pattern::Group(a, b) | Pattern::Interleave(a, b) => union(
                self.attr_contents(a, ns, local, id),
                self.attr_contents(b, ns, local, id),
            ),
            Pattern::After(a, _) | Pattern::OneOrMore(a) => self.attr_contents(a, ns, local, id),
            Pattern::Ref(i) => {
                if !self.contents_busy.borrow_mut().insert(*i) {
                    self.contents_cut.set(true);
                    return Rc::new(Vec::new());
                }
                let r = self.attr_contents(&self.defs[*i], ns, local, id);
                self.contents_busy.borrow_mut().remove(i);
                r
            }
            _ => Rc::new(Vec::new()),
        };
        if !self.contents_cut.get() {
            self.contents_memo
                .borrow_mut()
                .insert(key, (p.clone(), r.clone()));
        }
        r
    }

    /// `att_deriv`'s walk, pruned by [`Env::may_carry`] (a branch that cannot
    /// hold this attribute derives to `NotAllowed`, so it is not walked), with
    /// the value test at a matching leaf supplied by the caller.
    fn att_deriv_id(
        &self,
        p: &Pat,
        ns: &str,
        local: &str,
        id: u32,
        value_ok: &dyn Fn(&Pat) -> bool,
    ) -> Pat {
        if !self.may_carry(p, ns, local, id, false) {
            return not_allowed();
        }
        match &**p {
            Pattern::Choice(a, b) => choice(
                self.att_deriv_id(a, ns, local, id, value_ok),
                self.att_deriv_id(b, ns, local, id, value_ok),
            ),
            Pattern::Group(a, b) => choice(
                group(self.att_deriv_id(a, ns, local, id, value_ok), b.clone()),
                group(a.clone(), self.att_deriv_id(b, ns, local, id, value_ok)),
            ),
            Pattern::Interleave(a, b) => choice(
                interleave(self.att_deriv_id(a, ns, local, id, value_ok), b.clone()),
                interleave(a.clone(), self.att_deriv_id(b, ns, local, id, value_ok)),
            ),
            Pattern::After(a, b) => after(self.att_deriv_id(a, ns, local, id, value_ok), b.clone()),
            Pattern::OneOrMore(a) => group(
                self.att_deriv_id(a, ns, local, id, value_ok),
                choice(one_or_more(a.clone()), empty()),
            ),
            Pattern::Attribute(nc, content) => {
                if nc.contains(ns, local) && value_ok(content) {
                    empty()
                } else {
                    not_allowed()
                }
            }
            Pattern::Ref(i) => self.att_deriv_id(&self.defs[*i], ns, local, id, value_ok),
            _ => not_allowed(),
        }
    }

    /// [`Env::attr_name_allowed`], answered from [`Env::may_carry`]'s memo.
    /// The two walk the same edges (`after_rest` makes `may_carry` follow
    /// both halves of an `After`, as this does), and differ only on a `Ref`
    /// cycle, where `may_carry` answers true and this answers false; on the
    /// cut the memo is not trusted and the original walk decides.
    fn name_allowed(&self, p: &Pat, ns: &str, local: &str) -> bool {
        let id = self.attr_id(ns, local);
        let cuts = self.carry_cuts.get();
        let r = self.may_carry(p, ns, local, id, true);
        if self.carry_cuts.get() == cuts {
            r
        } else {
            self.attr_name_allowed(p, ns, local, &mut HashSet::new())
        }
    }

    /// Whether an attribute of name `ns:local` is permitted anywhere in `p`,
    /// ignoring its value. Used only to classify an already-failed attribute:
    /// if the name is allowed here, the failure was the value, not the name.
    ///
    /// Walked like `expected_names` - through the compositors, following each
    /// `Ref` once under a visited-guard so a recursive grammar terminates.
    fn attr_name_allowed(
        &self,
        p: &Pat,
        ns: &str,
        local: &str,
        visited: &mut HashSet<usize>,
    ) -> bool {
        match &**p {
            Pattern::Attribute(nc, _) => nc.contains(ns, local),
            Pattern::Choice(a, b)
            | Pattern::Group(a, b)
            | Pattern::Interleave(a, b)
            | Pattern::After(a, b) => {
                self.attr_name_allowed(a, ns, local, visited)
                    || self.attr_name_allowed(b, ns, local, visited)
            }
            Pattern::OneOrMore(a) => self.attr_name_allowed(a, ns, local, visited),
            Pattern::Ref(i) => {
                visited.insert(*i) && self.attr_name_allowed(&self.defs[*i], ns, local, visited)
            }
            _ => false,
        }
    }

    /// Memoized: the result depends on `p` alone, and elements of one kind
    /// reach the same interned pattern here, so without it the whole
    /// remaining content model was rebuilt, `Ref`s expanded, once per element.
    fn start_tag_close_deriv(&self, p: &Pat) -> Pat {
        let key = Rc::as_ptr(p) as usize;
        if let Some((_, hit)) = self.close_memo.borrow().get(&key) {
            return hit.clone();
        }
        let r = self.start_tag_close_deriv_uncached(p);
        self.close_memo
            .borrow_mut()
            .insert(key, (p.clone(), r.clone()));
        r
    }

    fn start_tag_close_deriv_uncached(&self, p: &Pat) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => {
                choice(self.start_tag_close_deriv(a), self.start_tag_close_deriv(b))
            }
            Pattern::Group(a, b) => {
                group(self.start_tag_close_deriv(a), self.start_tag_close_deriv(b))
            }
            Pattern::Interleave(a, b) => {
                interleave(self.start_tag_close_deriv(a), self.start_tag_close_deriv(b))
            }
            Pattern::OneOrMore(a) => one_or_more(self.start_tag_close_deriv(a)),
            Pattern::After(a, b) => after(self.start_tag_close_deriv(a), b.clone()),
            // an attribute that was never matched is now an error
            Pattern::Attribute(_, _) => not_allowed(),
            Pattern::Ref(i) => self.start_tag_close_deriv(&self.defs[*i]),
            _ => p.clone(),
        }
    }

    /// `start_tag_close_deriv` with every attribute still wanted taken as
    /// present: Jing's `ignoreMissingAttributes`. Only for recovery, after the
    /// missing attribute has been blamed, so the element's content is still
    /// checked against its own model.
    fn start_tag_close_recover(&self, p: &Pat) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(
                self.start_tag_close_recover(a),
                self.start_tag_close_recover(b),
            ),
            Pattern::Group(a, b) => group(
                self.start_tag_close_recover(a),
                self.start_tag_close_recover(b),
            ),
            Pattern::Interleave(a, b) => interleave(
                self.start_tag_close_recover(a),
                self.start_tag_close_recover(b),
            ),
            Pattern::OneOrMore(a) => one_or_more(self.start_tag_close_recover(a)),
            Pattern::After(a, b) => after(self.start_tag_close_recover(a), b.clone()),
            Pattern::Attribute(_, _) => empty(),
            Pattern::Ref(i) => self.start_tag_close_recover(&self.defs[*i]),
            _ => p.clone(),
        }
    }

    fn end_tag_deriv(&self, p: &Pat) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(self.end_tag_deriv(a), self.end_tag_deriv(b)),
            Pattern::After(a, b) => {
                if self.nullable(a) {
                    b.clone()
                } else {
                    not_allowed()
                }
            }
            Pattern::Ref(i) => self.end_tag_deriv(&self.defs[*i]),
            _ => not_allowed(),
        }
    }

    // The two tree-walking derivatives collect a `blames` list so a failed
    // validation can name *which* nodes broke the content model (issues
    // #17/#18), and — with lightweight error recovery — *all* of them, not just
    // the first (matching epubcheck, which lists every offending node). The
    // recovery is deliberately bounded: when a child element's *name* isn't
    // allowed at its position, it's reported and skipped (the rest of the
    // siblings are still checked); a child whose own attributes or content can't
    // be validated is reported and then halts that branch. A document is valid
    // iff `blames` stays empty — recovery may leave the final pattern nullable
    // even when errors were found, so nullability is no longer the oracle.
    /// Validate `parent`'s children against pattern `p`.
    ///
    /// `in_rejected` marks the one descent that still passes the *parent's*
    /// pattern down: into an element the grammar defines nowhere, so it has no
    /// model of its own to offer (see the call site). In that mode loose text
    /// is ignored - the container is gone, so its text can't be "not allowed
    /// here" against a model it was never going to satisfy, and scoring it
    /// would double-report. Element children are still checked, so a bad
    /// element nested inside a bad container is still found.
    fn children_deriv<'d, 'i>(
        &self,
        p: &Pat,
        parent: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
        in_rejected: bool,
    ) -> Pat {
        let mut cur = p.clone();
        for n in self.island_children(parent, blames) {
            if n.is_element() && self.is_removed_ns(n.tag_name().namespace().unwrap_or("")) {
                continue;
            }
            if n.is_element() {
                let ns = n.tag_name().namespace().unwrap_or("");
                let local = n.tag_name().name();
                if is_not_allowed(&self.start_tag_open(&cur, ns, local)) {
                    // A custom element is allowed wherever `<span>` is, and the
                    // question has to be asked *of the pattern at this
                    // position* - which is why this sits here rather than at
                    // the report level. The first attempt tested the blame's
                    // `expected` list for "span" and was wrong in a way worth
                    // recording: `expected_names` walks `After(content, rest)`
                    // into `rest` whenever `content` is nullable, so inside
                    // `<ul>` - whose model is `zeroOrMore(li)`, nullable - the
                    // set also holds everything that may follow `</ul>`,
                    // including `span`. It read as "phrasing is allowed here"
                    // and silently accepted `<ul><my-item/></ul>`, which
                    // epubcheck rejects. `start_tag_open_deriv` answers the
                    // real question and cannot leak that way.
                    //
                    // Accepted without consuming, exactly like the rejection
                    // path below: every flow/phrasing position in this grammar
                    // is `mixed(zeroOrMore(...))`, so consuming or not is
                    // indistinguishable, and not consuming keeps one recovery
                    // shape instead of two.
                    if self.custom_elements
                        && ns == XHTML_NS
                        && local.contains('-')
                        && !is_not_allowed(&self.start_tag_open(&cur, XHTML_NS, "span"))
                    {
                        // Its children are checked against `cur`, the same
                        // "transparent content" the rejection path uses, which
                        // is what epubcheck's `common.inner.transparent.flow`
                        // amounts to. Attributes go unchecked, matching its
                        // `attr.any*`.
                        let _ = self.children_deriv(&cur, n, blames, true);
                        continue;
                    }
                    // **Not allowed *yet*** (Jing's `startTagOpenRecoverDeriv`):
                    // the element is in the model, but required content ahead
                    // of it is missing. Jing says so once, "element X not
                    // allowed yet; missing required element Y", and carries on
                    // as if Y had been there, consuming X. So the parent is not
                    // also incomplete, and what follows is judged from after X.
                    // `<epub:switch><epub:default/></epub:switch>` was two
                    // findings here (the default not allowed, the switch
                    // incomplete) and is one there; `<epub:default/>` before a
                    // `<epub:case>` was the same two plus nothing for the case,
                    // where epubcheck reports the case as not allowed after the
                    // default. Measured on 5.4.0 over 15 switch shapes.
                    let recovered = self.start_tag_open_recover(&cur, ns, local);
                    if !is_not_allowed(&recovered) {
                        let mut required = Vec::new();
                        self.required_names(&cur, &mut required, &mut HashSet::new());
                        blames.push(Blame::Element(
                            n,
                            ElementFault::NotAllowedYet(required.into_iter().next()),
                        ));
                        cur = self.child_deriv_opened(recovered, n, blames);
                        if is_not_allowed(&cur) {
                            break;
                        }
                        continue;
                    }
                    // Name not allowed here: report and skip it, keeping `cur`
                    // (an element that never fit can't have consumed anything),
                    // so the remaining siblings are still validated. `cur` is
                    // the pattern still expected at this position, so its
                    // first-set is exactly what would have been accepted.
                    let mut expected = Vec::new();
                    self.expected_names(&cur, &mut expected, &mut HashSet::new());
                    blames.push(Blame::Element(
                        n,
                        ElementFault::NotAllowed(expected, self.element_scope(n)),
                    ));
                    // Descend into the rejected element against *its own* model
                    // from the grammar, not against `cur`. The returned pattern
                    // is discarded either way, so siblings still see the
                    // pre-rejection `cur`.
                    //
                    // Checking the subtree against `cur` - the parent's model -
                    // is what #69 was: a misplaced element's descendants were
                    // scored against a model they were never in the scope of.
                    // Nested `<span>`s inside a `<span>` misplaced in
                    // `<blockquote>` each drew their own "not allowed here"
                    // (one real book: we reported 944 where epubcheck reports
                    // 316, the surplus being entirely depth 2 and 3), while a
                    // `<div>` inside that same `<span>` - legal in the
                    // blockquote model, illegal in span's - was *missed*. Same
                    // root cause, both directions.
                    //
                    // `element_model` returning `None` means the grammar has
                    // no element of this name *anywhere* - an obsolete
                    // `<center>`, an HTML5 `<nav>` in EPUB 2 - so there is no
                    // model to check the subtree against. Then, and only then,
                    // fall back to the pre-#69 behaviour of descending with
                    // `cur`: that is what names the obsolete `<font>`/`<s>`
                    // buried inside a `<center>`, which epubcheck does report
                    // and which #24 exists for.
                    //
                    // The two branches are not interchangeable, and measuring
                    // one shape does not settle the other. epubcheck's own
                    // messages keep them apart too - "not allowed *here*" for
                    // an element the grammar has, "not allowed *anywhere*" for
                    // one it doesn't.
                    match self.element_model(ns, local) {
                        Some(model) => {
                            let _ = self.child_deriv(&model, n, blames);
                        }
                        None => {
                            // A subtree in a namespace the grammar does not
                            // declare at all is ONE excursion, not one fault
                            // per element (#92). MathML in an EPUB 2 document
                            // is the case that found this: `schema/20` never
                            // includes a MathML grammar, so every descendant
                            // was scored against the parent's block model and
                            // reported. One real book re-declared as EPUB 2
                            // drew 243 483 findings from us against epubcheck's
                            // 10 475 - the only shape anywhere where our
                            // RSC-005 count exceeds its.
                            //
                            // epubcheck says the same thing in one message,
                            // "elements from namespace X are not allowed", and
                            // stops descending.
                            //
                            // The namespace test is what keeps #24 working.
                            // An obsolete `<center>` is in the XHTML namespace,
                            // which the grammar declares plenty of elements in,
                            // so its subtree is still walked and the `<font>`
                            // buried inside it still reported.
                            if self.namespace_is_declared(ns) {
                                self.rejected_subtree(n, blames);
                            }
                        }
                    }
                    continue;
                }
                cur = self.child_deriv(&cur, n, blames);
                if is_not_allowed(&cur) {
                    break; // the child's own attributes/content couldn't recover
                }
            } else if n.is_text() {
                if in_rejected {
                    continue;
                }
                let s = n.text().unwrap_or("");
                if is_ws(s) {
                    // Whitespace is harmless: `choice(cur, NA) = cur`, so an
                    // ignorable run never disturbs the pattern.
                    cur = choice(cur.clone(), self.text_deriv_top(&cur, s));
                } else {
                    let d = self.text_deriv_top(&cur, s);
                    if is_not_allowed(&d) {
                        // Loose text not allowed: report *the run itself* and
                        // skip, keeping `cur`. Blaming `parent` here was #68 -
                        // every stray run in a document collapsed onto the
                        // parent's single line:column.
                        blames.push(Blame::Text { parent, run: n });
                    } else {
                        cur = d;
                    }
                }
            }
        }
        cur
    }

    /// `parent`'s children with every OPS `switch` replaced by its
    /// `default`'s children (OPS 2.0.1 § 2.6.3.1.3), recursively; the plain
    /// child list when the grammar has no `ops_switch`. Each switch is
    /// checked against Appendix B on the way, its findings added to
    /// `blames`. A switch with no `default` contributes nothing, so the
    /// parent is judged as if the switch were absent - after the switch
    /// itself has been reported incomplete.
    ///
    /// The plain case allocates nothing: it is every element of every
    /// document, and a switch is rare even in EPUB 2.
    fn island_children<'d, 'i>(
        &self,
        parent: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
    ) -> Kids<'d, 'i> {
        match self.ops_switch {
            Some(sw) if parent.children().any(|c| is_ops(c, "switch")) => {
                let mut out = Vec::new();
                self.push_island_children(sw, parent, blames, &mut out, false);
                Kids::Flat(out.into_iter())
            }
            _ => Kids::Plain(parent.children()),
        }
    }

    fn push_island_children<'d, 'i>(
        &self,
        sw: &Grammar,
        parent: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
        out: &mut Vec<roxmltree::Node<'d, 'i>>,
        elements_only: bool,
    ) {
        for n in parent.children() {
            if is_ops(n, "switch") {
                blames.extend(validate_node_report(sw, n));
                if let Some(d) = n.children().find(|c| is_ops(*c, "default")) {
                    // Elements only: text in a `default` is the switch's own
                    // fault, already blamed against Appendix B above.
                    self.push_island_children(sw, d, blames, out, true);
                }
            } else if !elements_only || n.is_element() {
                out.push(n);
            }
        }
    }

    /// Walk the subtree of an element the grammar defines **nowhere**, blaming
    /// nothing for being misplaced.
    ///
    /// This is the measured behaviour, not a simplification (issue #94).
    /// Handed `<center>` — obsolete, so absent from `schema/20` entirely —
    /// epubcheck blames **no** child of it for its position, whatever the
    /// child is. It validates each child's *content* against that child's own
    /// model and reports only what breaks there. Twelve shapes, one book each
    /// against 5.3.0:
    ///
    /// - `<center><font/><s/></center>` — one message, for `center` alone;
    ///   `font` and `s` are obsolete too, so there is no model to break.
    /// - `<center><li>x</li></center>` and `<center><tr><td>x</td></tr></center>`
    ///   — `li` and `tr` are real elements in a wildly wrong place and are
    ///   **not** reported. Their content is legal for them, so nothing is.
    /// - `<center><span><font/></span></center>` — the `font` is reported,
    ///   against **span's inline model**, not the block model `center` sat in.
    /// - `<center><center><font/></center></center>` — silence throughout: two
    ///   elements with no model, so the walk never finds one to check against.
    ///
    /// Before this, the whole subtree was scored against the *enclosing*
    /// pattern, which blamed every misplaced child and gave the survivors the
    /// wrong `expected` list. That is issue #69's mistake one level in — the
    /// `Some(model)` branch above was fixed for it and this branch was not.
    ///
    /// **Text is ignored**, as it was under the flag this replaces: the
    /// container is gone, so its text cannot be "not allowed here" against a
    /// model it was never going to satisfy.
    ///
    /// Splitting this out is also what issue #94 asked for before anyone
    /// re-attempted it: the old `in_rejected` flag served this *and* a custom
    /// element's transparent content, and the two are not interchangeable.
    /// Suppressing on the shared flag silenced `<p><my-el><div/></my-el></p>`.
    /// The custom-element path keeps `children_deriv(.., true)`; only this one
    /// moved.
    fn rejected_subtree<'d, 'i>(
        &self,
        parent: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
    ) {
        for n in self
            .island_children(parent, blames)
            .filter(|n| n.is_element())
        {
            let ns = n.tag_name().namespace().unwrap_or("");
            if self.is_removed_ns(ns) {
                continue;
            }
            let local = n.tag_name().name();
            match self.element_model(ns, local) {
                Some(model) => {
                    let _ = self.child_deriv(&model, n, blames);
                }
                None => {
                    if self.namespace_is_declared(ns) {
                        self.rejected_subtree(n, blames);
                    }
                }
            }
        }
    }

    fn child_deriv<'d, 'i>(
        &self,
        p: &Pat,
        node: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
    ) -> Pat {
        let ns = node.tag_name().namespace().unwrap_or("");
        let local = node.tag_name().name();
        let cur = self.start_tag_open(p, ns, local);
        if is_not_allowed(&cur) {
            // Only reached for the root element; sibling name-mismatches are
            // handled (and skipped) in `children_deriv`.
            let mut expected = Vec::new();
            self.expected_names(p, &mut expected, &mut HashSet::new());
            blames.push(Blame::Element(
                node,
                ElementFault::NotAllowed(expected, self.element_scope(node)),
            ));
            return cur;
        }
        self.child_deriv_opened(cur, node, blames)
    }

    /// The rest of [`child_deriv`](Self::child_deriv), from the pattern its
    /// start tag opened into: attributes, content, end tag.
    fn child_deriv_opened<'d, 'i>(
        &self,
        opened: Pat,
        node: roxmltree::Node<'d, 'i>,
        blames: &mut Vec<Blame<'d, 'i>>,
    ) -> Pat {
        let mut cur = opened;
        // Set when an attribute is *present* but its value is rejected. The
        // recovery below reverts such an attribute as if it were never
        // written, which is right for carrying on — and wrong for the
        // required-attribute check at the close of the start tag, which then
        // concludes the element is missing what it actually has. See the
        // guard on that push.
        let mut value_rejected = false;
        for att in node.attributes() {
            let ans = att.namespace().unwrap_or("");
            if self.is_removed_ns(ans) {
                continue;
            }
            let prev = cur.clone();
            cur = self.att_deriv(&cur, ans, att.name(), att.value());
            if is_not_allowed(&cur) {
                // *This* attribute is the culprit — pin it, so the finding can
                // target `@name`. Distinguish the two ways it can fail: an
                // attribute of this name isn't allowed at all, vs. the name is
                // allowed but its value doesn't satisfy the datatype. Only the
                // first is "not allowed here"; the second is a value error, and
                // the value is worth quoting. `att_deriv` collapses both into
                // NotAllowed, so re-ask ignoring the value to tell them apart.
                let invalid_value = self.name_allowed(&prev, ans, att.name());
                let fault = if invalid_value {
                    AttributeFault::InvalidValue(self.value_requirement(
                        &prev,
                        ans,
                        att.name(),
                        att.value(),
                    ))
                } else {
                    AttributeFault::NotAllowed(self.attribute_scope(node, ans, att.name()))
                };
                value_rejected |= invalid_value;
                blames.push(Blame::Attribute(node, att, fault));
                // Recover and keep going, same "report and skip" shape as
                // `children_deriv`'s element-name-mismatch handling: revert
                // to the state entering this attribute (as if the bad one
                // were never there) so the *rest* of this element's
                // attributes, content, and children still get checked.
                // Before #36 removed the permissive wildcard, an element
                // could have at most one blamed attribute in practice (an
                // unknown name was always silently accepted, so only a
                // genuinely invalid *value* on an explicitly-defined
                // attribute ever reached this branch, and real documents
                // rarely repeat that on the same element) - #36 is what
                // makes multiple simultaneous unknown attributes on one
                // element a real, common case (`<p fake="fake"
                // clas="header">`, #31's own worked example), so bailing
                // out after the first was a latent gap this is the first
                // real trigger for.
                // An attribute whose *name* is allowed and whose value is not
                // is consumed rather than reverted: the element has it, as
                // Jing treats it, so a required slot it fills stays filled
                // and the content model carries on. Reverting it emptied the
                // slot, the start tag then closed to NotAllowed, and the
                // element's own content drew follow-on findings: EPUB 2
                // `<bdo dir="auto">x</bdo>` was a value error *and* "stray
                // text in bdo", one finding in epubcheck. An unknown name is
                // still reverted, as it can fill nothing.
                cur = if invalid_value {
                    let consumed = self.att_deriv_id(
                        &prev,
                        ans,
                        att.name(),
                        self.attr_id(ans, att.name()),
                        &|_| true,
                    );
                    if is_not_allowed(&consumed) {
                        prev
                    } else {
                        consumed
                    }
                } else {
                    prev
                };
                continue;
            }
        }
        let before_close = cur.clone();
        cur = self.start_tag_close_deriv(&cur);
        // **Not when an attribute we just reverted is the one it wants** (#123).
        // The revert above is what makes the element look incomplete: an
        // `<epub:trigger action="zzz">` has its required `action`, the value
        // fails the enumeration, we drop the attribute to keep going, and the
        // close then reports it missing. epubcheck gives one finding there —
        // the value error — and we gave two, the second inviting the author to
        // add an attribute already written on the line above.
        //
        // Only `InvalidValue` sets the flag. A `NotAllowed` attribute has an
        // unknown name, so reverting it can never have emptied a required
        // slot, and suppressing on that would hide a real missing attribute.
        //
        // The cost, stated because it is a real one: an element that both
        // carries an invalid value *and* is genuinely missing a different
        // required attribute now reports only the first. It is still reported,
        // still with a precise message, and the corpus's 255 strict scenarios
        // are unchanged by this.
        if is_not_allowed(&cur) && !value_rejected {
            let mut missing = Vec::new();
            self.required_attribute_names(&before_close, &mut missing, &mut HashSet::new());
            blames.push(Blame::Element(
                node,
                ElementFault::MissingAttribute(missing),
            ));
            // Recover the same way #60 did for incomplete content: take the
            // continuation the derivative is already holding, so the element's
            // *siblings* are still checked. Returning NotAllowed made
            // `children_deriv` break, so one missing required attribute
            // silenced the rest of the document.
            //
            // Measured on a real book: 72 `<img>` elements with no `alt` (which
            // XHTML 1.1 requires), epubcheck reports 73, we reported 2 - one per
            // file, because the walk stopped at the first. Found by the count
            // comparison in `compare`; the ID sets agreed, so nothing else
            // could see it.
            //
            // `end_tag_recover` takes `After(_, rest) -> rest` without the
            // nullability check, which is exactly "carry on as if this element
            // had been well-formed". The blame is already recorded, so this
            // cannot silently accept anything.
            //
            // **But the content is still checked first**, against the model
            // with the missing attributes taken as present, as Jing does
            // (`ignoreMissingAttributes`). Returning straight away skipped
            // the element's whole subtree: an `<object>` with no `data` hid
            // the `<param>` inside it, which epubcheck reports as well
            // (`obsolete-object-param-error`, two findings there, one here).
            cur = self.start_tag_close_recover(&before_close);
            if is_not_allowed(&cur) {
                return self.end_tag_recover(&before_close);
            }
        } else if is_not_allowed(&cur) {
            // The value error already blamed is the whole finding (#123); go
            // on into the content the same way rather than descending with
            // `NotAllowed`, which no child can satisfy.
            cur = self.start_tag_close_recover(&before_close);
            if is_not_allowed(&cur) {
                return self.end_tag_recover(&before_close);
            }
        }
        cur = self.children_deriv(&cur, node, blames, false);
        if is_not_allowed(&cur) {
            return cur; // a descendant failed; `children_deriv` recorded it
        }
        // Known granularity difference, left as is (measured 2026-08-11).
        // `<epub:switch><epub:default/></epub:switch>` - model `case+,
        // default` - draws two findings here (the default "not allowed here"
        // *and* the switch "incomplete") where epubcheck draws one, merged:
        // "element epub:default not allowed yet; missing required element
        // epub:case".
        //
        // Suppressing the parent's incomplete-content blame whenever a child
        // was rejected was tried and reverted: epubcheck reports **both** when
        // the rejected child is unknown to the parent's model, which is
        // exactly #65's EPUB 2 `<body><nav/></body>` from a real user report
        // (MobileRead #134). The distinction is "not allowed *yet*" - the
        // child is in this model but out of order - versus "not allowed at
        // all", and telling them apart needs a membership query over the
        // parent's whole model that nothing else here wants.
        //
        // Not worth building on speculation: the shape needs a model with a
        // required sequence and an author supplying a later member first, and
        // the only one in the grammar is a deprecated element. 0 of 146 shelf
        // books are affected.
        let inside = cur.clone();
        cur = self.end_tag_deriv(&cur);
        if is_not_allowed(&cur) {
            // What the model still wants, in epubcheck's own two forms: the
            // single element it demands next, else the set of alternatives
            // that would have satisfied it.
            let mut required = Vec::new();
            self.required_names(&inside, &mut required, &mut HashSet::new());
            let missing = required.into_iter().next();
            let mut expected = Vec::new();
            if missing.is_none() {
                self.expected_names(&inside, &mut expected, &mut HashSet::new());
            }
            blames.push(Blame::Element(
                node,
                ElementFault::IncompleteContent { missing, expected },
            ));
            // Recover: carry on as if this element's content had been
            // complete, so its *siblings* are still checked. Without this a
            // body of four empty containers reported only the first, where
            // epubcheck names all four, and an author fixed them one run at a
            // time (#60, promised to Doitsu on MobileRead #126).
            //
            // The continuation is exact rather than guessed. `end_tag_deriv`
            // turns `After(content, rest)` into `rest` only when `content` is
            // nullable; `rest` is the outer pattern already advanced past this
            // whole element, and it is sitting right there either way. So the
            // recovery is "take `rest` regardless", not an approximation of
            // where the parser should resume - which is why this cannot
            // cascade the way a guessed resume point would.
            cur = self.end_tag_recover(&inside);
        }
        cur
    }

    /// The continuation after an element whose content did not satisfy its
    /// model — `After(_, rest) -> rest`, ignoring the nullability check
    /// `end_tag_deriv` applies. Only for error recovery: taking this without
    /// having recorded a blame would silently accept invalid content.
    fn end_tag_recover(&self, p: &Pat) -> Pat {
        match &**p {
            Pattern::Choice(a, b) => choice(self.end_tag_recover(a), self.end_tag_recover(b)),
            Pattern::After(_, b) => b.clone(),
            Pattern::Ref(i) => self.end_tag_recover(&self.defs[*i]),
            _ => not_allowed(),
        }
    }
}

fn is_not_allowed(p: &Pat) -> bool {
    matches!(**p, Pattern::NotAllowed)
}

/// How far a "not allowed" reaches. The message says no more than the grammar
/// shows: the wider forms are used only when *no* definition of the element
/// admits the attribute, or no definition of the element exists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// At this position. Another position may allow it.
    Here,
    /// Nowhere on this element, in a grammar with no edition of its own.
    Element,
    /// Nowhere in this edition of EPUB's XHTML (see `Grammar::edition`).
    Edition(&'static str),
}

/// Which way an element broke the content model - the three distinct faults an
/// [`Blame::Element`] can stand for. Kept separate because they need different
/// wording: an element that is simply misplaced is *not* the same as one whose
/// content or attributes are the problem, and reporting all of them as "not
/// allowed here" would be plainly wrong for two of the three cases. Stray
/// character data was a fourth until #68 moved it to [`Blame::Text`], where it
/// can carry the offending node instead of its parent.
/// Which way an attribute broke the content model. An attribute *name* that
/// isn't permitted here and a permitted attribute with an invalid *value* are
/// different problems and need different wording - "not allowed here" is
/// wrong for the second, which is a real value we can quote.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AttributeFault {
    /// No attribute of this name is allowed at this position.
    NotAllowed(Scope),
    /// The name is allowed, but the value doesn't satisfy its datatype.
    /// Holds what the value had to be, where that can be said in full, as a
    /// phrase that follows "it must be".
    InvalidValue(Option<String>),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ElementFault {
    /// The element itself is not permitted at this position. Carries the
    /// local names that *would* have been accepted there (the pattern's
    /// first-set at the point of rejection), for the "; expected one of …"
    /// tail - empty when the position admits only wildcard-named content, in
    /// which case no suggestion is made.
    NotAllowed(Vec<String>, Scope),
    /// The element is in the model but arrived before required content:
    /// Jing's "not allowed yet; missing required element X", with the one
    /// element the model demands first when it demands exactly one. A
    /// consumer sees the same `element_not_allowed` kind as for
    /// [`NotAllowed`](ElementFault::NotAllowed).
    NotAllowedYet(Option<String>),
    /// The element is missing one or more required attributes, named.
    ///
    /// epubcheck spells them out — `missing required attributes "content"
    /// and "name"` — and a bare "is missing a required attribute" leaves the
    /// author to work out which one, on an element whose whole attribute set
    /// is written right there. Reported by JSWolf on an EPUB 2 `<meta>` whose
    /// `name`/`content` pair had been replaced by an EPUB 3 `property`
    /// (MobileRead #256).
    ///
    /// Empty when the pattern demands an attribute it cannot name — a
    /// wildcard name class — in which case the message stays generic.
    MissingAttribute(Vec<String>),
    /// The element's content is incomplete - a required child is absent.
    ///
    /// `missing` is the one element the model demands next, when it demands
    /// exactly one (see `required_names`). `expected` is the first-set at the
    /// same point, used when the model offers a choice and so has no single
    /// missing name. epubcheck draws the same distinction, in the same two
    /// message forms.
    IncompleteContent {
        missing: Option<String>,
        expected: Vec<String>,
    },
}

/// An attribute's name as the author wrote it, prefix included.
///
/// `roxmltree` hands back the local name, so `epub:type` arrives as `type` -
/// and "attribute \"type\" is not allowed here" on an `<a>` sends the reader
/// hunting for a `type` attribute that is, in fact, perfectly legal there.
/// epubcheck names the attribute in full, and so should we.
///
/// The prefix is reconstructed from the namespace rather than read off the
/// source, because the parse tree no longer has the source spelling. A
/// document is free to bind these namespaces to other prefixes; the
/// conventional one is what a reader will recognise, and getting it exactly
/// right would mean threading the element's namespace declarations through
/// for a cosmetic gain.
fn qualified_attribute_name(a: &roxmltree::Attribute) -> String {
    let prefix = match a.namespace() {
        Some("http://www.idpf.org/2007/ops") => "epub:",
        Some("http://www.w3.org/XML/1998/namespace") => "xml:",
        Some("http://www.w3.org/1999/xlink") => "xlink:",
        // The OPF namespace joined this list when EPUB 3 package metadata
        // started being checked: a converted OPF 2 book carries
        // `opf:file-as`/`opf:role`/`opf:scheme` on its `dc:` elements, and
        // "attribute \"file-as\" is not allowed here" names something that
        // does not appear anywhere in the reader's file. Its absence also
        // made us inconsistent with ourselves, since `epub:type` on the same
        // book was already reported in full.
        Some("http://www.idpf.org/2007/opf") => "opf:",
        _ => "",
    };
    format!("{prefix}{}", a.name())
}

/// Where content-model validation failed (issues #17/#18): an element (tagged
/// with *how* it failed, see [`ElementFault`]), a run of character data, or a
/// specific present attribute of an element. The [`Attribute`](Blame::Attribute)
/// case lets the diagnostic pin `@name` (with a real position + element path)
/// when the violation is attribute-level (e.g. `attribute "role" is not allowed
/// here`), rather than only naming the containing element.
///
/// [`Text`](Blame::Text) is a variant rather than a fifth [`ElementFault`]
/// because the two carry *different nodes*, and conflating them cost real
/// precision (issue #68): loose text was blamed on its containing element, so
/// every stray run in a file reported the same line and the same path. Nothing
/// downstream could tell them apart, let alone act on one. The offending node
/// here is the text run itself; the containing element only supplies the name
/// the message reads back ("stray text … directly in `body`").
pub enum Blame<'d, 'i> {
    Element(roxmltree::Node<'d, 'i>, ElementFault),
    /// A run of non-whitespace character data where the model admits none.
    ///
    /// Carries **both** nodes on purpose: `run` is the text node, which is what
    /// the finding's position and `…/text()[n]` path are taken from (#68 — every
    /// stray run in a document used to collapse onto its parent's single
    /// line:column), and `parent` is the containing element, which is what the
    /// message and `params[0]` name, since a text run has no name of its own.
    ///
    /// `parent` is a field rather than something [`describe`](Blame::describe)
    /// recovers with `run.parent()` because that recovery had to cope with a
    /// non-element parent and produced **empty `params`** on that branch. The
    /// branch was unreachable — the walk only reaches a run from inside an
    /// element — but "argued unreachable" is not what a contract promising
    /// `params[0]` is allowed to rest on (epubsana, 2026-08-22). The construction
    /// site already had the parent in hand, so carrying it makes the promise
    /// true by construction instead of by argument.
    Text {
        parent: roxmltree::Node<'d, 'i>,
        run: roxmltree::Node<'d, 'i>,
    },
    Attribute(
        roxmltree::Node<'d, 'i>,
        roxmltree::Attribute<'d, 'i>,
        AttributeFault,
    ),
}

impl<'d, 'i> Blame<'d, 'i> {
    /// Which of the six [`ViolationKind`](crate::report::ViolationKind)s this
    /// blame is.
    ///
    /// **This `match` must stay wildcard-free.** It is the only thing that turns
    /// a seventh `Blame`/fault state into a compile error rather than a silent
    /// reclassification of somebody's findings, and a consumer's
    /// `ViolationKind::ALL` test is the only backstop if it ever grows a `_`
    /// arm. The six states and the six kinds are the same six things; the enum
    /// exists because `describe()` renders this away into English and consumers
    /// were slicing it back out of the sentence.
    pub fn kind(&self) -> crate::report::ViolationKind {
        use crate::report::ViolationKind as K;
        match self {
            Blame::Element(_, ElementFault::NotAllowed(..)) => K::ElementNotAllowed,
            Blame::Element(_, ElementFault::NotAllowedYet(_)) => K::ElementNotAllowed,
            Blame::Element(_, ElementFault::IncompleteContent { .. }) => K::IncompleteContent,
            Blame::Element(_, ElementFault::MissingAttribute(_)) => K::MissingAttribute,
            Blame::Text { .. } => K::StrayText,
            Blame::Attribute(_, _, AttributeFault::NotAllowed(_)) => K::AttributeNotAllowed,
            Blame::Attribute(_, _, AttributeFault::InvalidValue(_)) => K::InvalidAttributeValue,
        }
    }

    /// The node whose source position anchors this finding: the element itself,
    /// the offending text run, or the element containing the blamed attribute.
    pub fn node(&self) -> roxmltree::Node<'d, 'i> {
        match self {
            Blame::Element(n, _) | Blame::Attribute(n, ..) => *n,
            // The run, not the parent - the position is the whole point of #68.
            Blame::Text { run, .. } => *run,
        }
    }

    /// Whether [`node`](Blame::node) is a text run rather than an element, so
    /// the caller can build a `…/text()[n]` path instead of resolving to the
    /// containing element. Callers that ignore this silently report the parent,
    /// which is exactly the defect #68 fixed.
    pub fn is_text(&self) -> bool {
        matches!(self, Blame::Text { .. })
    }

    /// The specific attribute this finding pins, when attribute-level.
    pub fn attribute(&self) -> Option<roxmltree::Attribute<'d, 'i>> {
        match self {
            Blame::Attribute(_, a, _) => Some(*a),
            Blame::Element(..) | Blame::Text { .. } => None,
        }
    }

    /// A human-readable description of the fault, naming the offending element
    /// or attribute, plus the same name as a structured `params` entry (for
    /// i18n / machine consumers). Replaces the old blanket "does not conform to
    /// the … schema" wording with something that says *what* is wrong, in the
    /// style of epubcheck's own RSC-005 messages.
    pub fn describe(&self) -> (String, Vec<String>) {
        match self {
            Blame::Element(n, fault) => {
                let name = n.tag_name().name();
                let mut params = vec![name.to_string()];
                let text = match fault {
                    ElementFault::NotAllowed(expected, scope) => {
                        let mut t = match scope {
                            Scope::Edition(edition) => {
                                format!("element \"{name}\" is not allowed in {edition}")
                            }
                            _ => format!("element \"{name}\" is not allowed here"),
                        };
                        // Name what would have fit - but only when the set is
                        // small enough to be a real constraint. Our grammar is
                        // deliberately permissive on nesting order (flow and
                        // phrasing share one large pool), so a loose position's
                        // first-set can run to 80+ names; that isn't "expected
                        // X", it's "almost anything is allowed here", and
                        // printing it would bury the actual problem. A tight
                        // model (an `<html>` wanting `head`, a table row wanting
                        // cells) yields a handful, which is exactly the case
                        // worth naming. epubcheck draws the same practical line.
                        // Threshold high enough to print a genuine content
                        // model (XHTML 1.1's body-level block set is ~22 names,
                        // which epubcheck lists in full), low enough to suppress
                        // our permissive pools' 80-name flow set, which is
                        // "almost anything" rather than a constraint.
                        // (hoisted to module scope: the incomplete-content
                        // branch below applies the same cap.)
                        let distinct = distinct_sorted(expected);
                        let collides = distinct.iter().any(|e| e == name);
                        if !distinct.is_empty() && distinct.len() <= MAX_SUGGESTED {
                            t.push_str(&format!("; expected {}", one_of(&distinct)));
                            params.extend(distinct);
                        }
                        // **When the offending name is also an expected one,
                        // the message contradicts itself** — `element "html"
                        // is not allowed here; expected "html"` (issue #84,
                        // BeckyDTP). It is true and useless, and the same
                        // shape was already noted for the package document,
                        // where an OEBPS 1.2 package produced nothing but
                        // `element package is not allowed here; expected
                        // package`.
                        //
                        // The names carry no namespace — `NotAllowed` holds
                        // local names by design — so when they collide, the
                        // namespace is the only thing that can differ, and
                        // naming the offending one is the whole diagnosis.
                        // epubcheck says `elements from namespace "" are not
                        // allowed`, which is the same fact from the other end.
                        //
                        // Appended, so the sentence reads the same with or
                        // without the collision, as in the incomplete-content
                        // branch below. A consumer dispatches on
                        // `violation_kind`, not on this wording.
                        if collides {
                            t.push_str(&match n.tag_name().namespace() {
                                None => " (same name, different namespace: this element is in no namespace)".to_string(),
                                Some(ns) => format!(
                                    " (same name, different namespace: this element is in \"{ns}\")"
                                ),
                            });
                        }
                        t
                    }
                    ElementFault::MissingAttribute(missing) => {
                        let distinct = distinct_sorted(missing);
                        // The names go into `params` too, after the element
                        // name — the same shape `NotAllowed` and
                        // `IncompleteContent` already use, and the reason
                        // this kind had none was that it did not know them.
                        // A consumer can now act on the finding (an `<img>`
                        // with no `alt` is 3,434 of the 3,434 occurrences on
                        // the local shelf) without parsing `text`.
                        params.extend(distinct.iter().cloned());
                        match distinct.len() {
                            0 => format!("element \"{name}\" is missing a required attribute"),
                            1 => format!(
                                "element \"{name}\" is missing the required attribute \"{}\"",
                                distinct[0]
                            ),
                            _ => format!(
                                "element \"{name}\" is missing required attributes {}",
                                quoted_and(&distinct)
                            ),
                        }
                    }
                    ElementFault::NotAllowedYet(missing) => match missing {
                        Some(m) => {
                            params.push(m.clone());
                            format!(
                                "element \"{name}\" is not allowed yet; missing required element \"{m}\""
                            )
                        }
                        None => format!("element \"{name}\" is not allowed yet"),
                    },
                    ElementFault::IncompleteContent { missing, expected } => {
                        // What is missing, *appended* rather than substituted.
                        // epubcheck says `element "html" incomplete; missing
                        // required element "body"` where this said only `has
                        // incomplete content`, and the difference is the whole
                        // diagnosis — #83 met it while wiring the NCX grammar,
                        // where every content model is a short required
                        // sequence.
                        //
                        // Appending keeps the short wording a prefix of the
                        // longer one. A consumer dispatches on
                        // `violation_kind`, not on this wording.
                        //
                        // Two forms, because epubcheck has two: a model
                        // demanding one particular element next names it, and
                        // one offering a choice lists the alternatives
                        // instead. An empty `<blockquote>` in EPUB 2 is the
                        // second kind and the dominant one on real books —
                        // 5,805 of the shelf's 6,247 incomplete-content
                        // findings — so leaving it bare would have improved
                        // the rare case and not the common one.
                        //
                        // An element with nothing in it is said to be empty:
                        // "incomplete" is true of it and says less.
                        let empty = n.children().all(|c| {
                            c.is_comment()
                                || c.is_pi()
                                || (c.is_text() && is_ws(c.text().unwrap_or_default()))
                        });
                        let (mut t, one, several) = if empty {
                            (
                                format!("element \"{name}\" is empty"),
                                "it must contain",
                                "it must contain",
                            )
                        } else {
                            (
                                format!("element \"{name}\" has incomplete content"),
                                "missing required element",
                                "expected",
                            )
                        };
                        if let Some(m) = missing {
                            t.push_str(&format!("; {one} \"{m}\""));
                            params.push(m.clone());
                        } else {
                            let distinct = distinct_sorted(expected);
                            if !distinct.is_empty() && distinct.len() <= MAX_SUGGESTED {
                                t.push_str(&format!("; {several} {}", one_of(&distinct)));
                                params.extend(distinct);
                            }
                        }
                        t
                    }
                };
                (text, params)
            }
            // The message names the *containing* element even though the
            // finding is anchored at the text run - "stray text directly in
            // body" is what the author needs to hear, and a text node has no
            // name of its own. The parent is carried by the variant, so there
            // is no recovery to fail and no branch that can leave `params`
            // empty - see [`Blame::Text`].
            Blame::Text { parent, .. } => {
                let name = parent.tag_name().name();
                (
                    format!(
                        "stray text is not allowed directly in \"{name}\"; wrap it in an element"
                    ),
                    vec![name.to_string()],
                )
            }
            Blame::Attribute(n, a, fault) => {
                let on = n.tag_name().name();
                let name = qualified_attribute_name(a);
                let name = name.as_str();
                match fault {
                    AttributeFault::NotAllowed(scope) => (
                        match scope {
                            Scope::Here => format!("attribute \"{name}\" is not allowed here"),
                            Scope::Element => {
                                format!("attribute \"{name}\" is not allowed on \"{on}\"")
                            }
                            Scope::Edition(edition) => format!(
                                "attribute \"{name}\" is not allowed on \"{on}\" in {edition}"
                            ),
                        },
                        vec![name.to_string()],
                    ),
                    // The name is fine; the value is the problem, so quote it -
                    // "not allowed here" would send the author looking at the
                    // wrong thing. Params carry the name then the value.
                    AttributeFault::InvalidValue(requirement) => (
                        format!(
                            "value of attribute \"{name}\" is invalid: \"{}\"{}",
                            a.value(),
                            match requirement {
                                Some(r) => format!("; it must be {r}"),
                                None => String::new(),
                            }
                        ),
                        vec![name.to_string(), a.value().to_string()],
                    ),
                }
            }
        }
    }
}

/// Cap on how many literal values an "it must be …" tail will list.
const MAX_LITERALS: usize = 8;

/// Cap on how many names a "; expected …" tail will list. See the long note at
/// its first use in `Blame::describe`: past this the set is "almost anything is
/// allowed here" rather than a constraint, and printing it buries the problem.
/// Both message forms that carry such a tail use this same cap.
const MAX_SUGGESTED: usize = 24;

/// The first-set as a stable, de-duplicated, sorted list - so both the count
/// (for the suggestion threshold) and the message order are deterministic
/// regardless of the order names fell out of the pattern.
fn distinct_sorted(names: &[String]) -> Vec<String> {
    let mut v: Vec<String> = names.to_vec();
    v.sort_unstable();
    v.dedup();
    v
}

/// Several names as epubcheck writes them in this one message: `"content"
/// and "name"`. Distinct from `one_of`, which is a *suggestion* list — this
/// is an enumeration of things all of which are missing, so "and" is the
/// correct conjunction and "one of" would be wrong.
fn quoted_and(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// One name reads as `"head"`; several as `one of "td", "th"`.
pub(crate) fn one_of(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    match quoted.as_slice() {
        [only] => only.clone(),
        _ => format!("one of {}", quoted.join(", ")),
    }
}

/// Validate a root element node against `grammar`, returning every node that
/// broke the content model ([`Blame`]) in document order — empty if the document
/// is valid. Each blame gives a real `line:column` and element path for its
/// diagnostic, instead of anchoring the whole document at its root and reporting
/// only the first problem (issues #17/#18).
pub fn validate_node_report<'d, 'i>(
    grammar: &Grammar,
    root: roxmltree::Node<'d, 'i>,
) -> Vec<Blame<'d, 'i>> {
    let mut env = Env::new(
        &grammar.defs,
        grammar.start.clone(),
        grammar.custom_elements,
    );
    env.ops_switch = grammar.ops_switch.as_deref();
    env.edition = grammar.edition;
    let mut blames = Vec::new();
    let p = env.child_deriv(&grammar.start, root, &mut blames);
    // Validity is "no blames": recovery may leave `p` nullable even after
    // finding errors. The nullability check here is only a defensive net — if a
    // pattern somehow ends non-nullable with nothing recorded, still surface the
    // document as invalid rather than silently pass it.
    if !env.nullable(&p) && blames.is_empty() {
        blames.push(Blame::Element(
            root,
            ElementFault::IncompleteContent {
                missing: None,
                expected: Vec::new(),
            },
        ));
    }
    blames
}

/// [`validate_node_report`] after removing every element (with its content)
/// and every attribute from a namespace not in `keep`, the reading OCF gives
/// `META-INF/container.xml`: EPUB 3.3 § 4.2.6.3.1 "MUST be valid to the
/// definition in this section after removing all elements and attributes from
/// other namespaces (including all attributes and contents of such
/// elements)", and OCF 2.0.1 § 3.5.1 says the same. Attributes with no
/// namespace are always kept. Nothing is copied: the walk skips those nodes.
pub fn validate_node_report_in_namespaces<'d, 'i>(
    grammar: &Grammar,
    root: roxmltree::Node<'d, 'i>,
    keep: &[&str],
) -> Vec<Blame<'d, 'i>> {
    let mut env = Env::new(
        &grammar.defs,
        grammar.start.clone(),
        grammar.custom_elements,
    );
    env.keep_ns = Some(keep);
    env.ops_switch = grammar.ops_switch.as_deref();
    env.edition = grammar.edition;
    let mut blames = Vec::new();
    let p = env.child_deriv(&grammar.start, root, &mut blames);
    if !env.nullable(&p) && blames.is_empty() {
        blames.push(Blame::Element(
            root,
            ElementFault::IncompleteContent {
                missing: None,
                expected: Vec::new(),
            },
        ));
    }
    blames
}

/// Validate an element that its context has already rejected, against the
/// grammar's **own** definition of that element - the recovery `child_deriv`
/// applies to a misplaced element inside the grammar (#69), offered to a
/// caller whose element sits where the grammar does not reach. The element
/// itself is not blamed; its attributes and content are. Empty when the
/// grammar defines no element of that name.
///
/// The caller is `svg::check_epub2_xhtml_children`'s, for XHTML inside an
/// inline EPUB 2 SVG: epubcheck reports the misplaced `body` and then, as Jing
/// does, checks what is inside it against XHTML's `body`.
pub fn validate_misplaced_element<'d, 'i>(
    grammar: &Grammar,
    node: roxmltree::Node<'d, 'i>,
) -> Vec<Blame<'d, 'i>> {
    let mut env = Env::new(
        &grammar.defs,
        grammar.start.clone(),
        grammar.custom_elements,
    );
    env.ops_switch = grammar.ops_switch.as_deref();
    env.edition = grammar.edition;
    let mut blames = Vec::new();
    let ns = node.tag_name().namespace().unwrap_or("");
    if let Some(model) = env.element_model(ns, node.tag_name().name()) {
        let _ = env.child_deriv(&model, node, &mut blames);
    }
    blames
}

/// Validate a root element node against `grammar` (valid iff nothing to blame).
pub fn validate_node(grammar: &Grammar, root: roxmltree::Node) -> bool {
    validate_node_report(grammar, root).is_empty()
}

/// Parse `xml` and validate its root element against `grammar`.
pub fn validate_xml(grammar: &Grammar, xml: &str) -> Result<bool, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    Ok(validate_node(grammar, doc.root_element()))
}
