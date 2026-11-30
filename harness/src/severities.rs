//! Does every finding we emit carry the severity epubcheck gives its id?
//!
//! **Why this exists.** OPF-004, OPF-004e and OPF-004f were errors here and
//! are warnings in epubcheck's `DefaultSeverities`, so a `prefix` with one
//! trailing space made a book INVALID that epubcheck passes. The ids had been
//! measured against epubcheck; the severities never were, and no epubcheck
//! fixture exercises those three, so `corpus` could not see it. A severity is
//! the part of a finding that moves the verdict, and it is a table lookup on
//! epubcheck's side - so it is checked against that table, mechanically.
//!
//! **How.** Every emission site in `src/` (outside test modules) where one of
//! our id constants is followed within three lines by `Severity::X` is
//! compared with `DefaultSeverities.java`. An id seen with two severities is
//! checked once per severity.
//!
//! **Blind spot.** A site whose severity is not written next to its id - a
//! helper that picks it, a severity held in a variable - is not seen. Those
//! are few, and the runtime half of the question (the severities the binary
//! actually prints, across corpus fixtures, shelf and probe books) caught the
//! same three and nothing else on 2026-10-07; if one is ever found that way,
//! write it into `ALLOWED` or fix the site, and say which here.
//!
//! **Deliberate differences** live in `ALLOWED`, each with its reason. An
//! entry that no longer matches anything fails the run too, so the list
//! cannot outlive what it excuses.
//!
//! **Second question, same sites: does the message's modal verb match its
//! severity?** A severity and the verb in the text come from one clause, so
//! an error that says "should" or a warning that says "must" has one of the
//! two wrong. CSS-001 was an error whose text said "not recommended"; four
//! more were found the same day (2026-11-30). The message is the call's
//! argument after `Severity::X`, cut at the first top-level comma, and only
//! its string literals are read: what is interpolated comes from the book,
//! and a book's own "must" is not ours. A message built elsewhere (a helper,
//! a variable, the schema engine) has no literal here and is counted as
//! unread, so the run says how much it did not see. Deliberate wording goes in
//! `MODAL_ALLOWED`, which fails the run when an entry stops matching, as
//! `ALLOWED` does.
//!
//! Usage:
//!     … --bin severities          # exit 1 on any unexplained difference
//!     … --bin severities --unread # also list the sites the modal check cannot read

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;

/// (id, our severity, why it differs from epubcheck on purpose).
///
/// FORMATS' `code` row (conventions#35) keeps this to grades above
/// epubcheck's: an epubcheck id may carry its own severity or a higher one,
/// never a lower. The last lower entry, RSC-007 at warning on the EPUB 2
/// package `<link>` arm, now uses RSC-007w (empty from 2026-10-12 until the
/// entry below).
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "OPF-013",
        "Error",
        "an EPUB 2 object whose type names another media type than the manifest's: \
         OPS 2.0.1 § 2.3.6 says the two must match (2026-11-11)",
    ),
    (
        "PKG-013",
        "Warning",
        "an EPUB 2 container with a second package rootfile: OCF 2.0.1 § 3.5.1 says \
         only one SHOULD be included, and a broken SHOULD is a warning (2026-11-13)",
    ),
];

/// (site, why its modal verb is right although it looks wrong for its
/// severity). The site is `path:line` as the run prints it.
const MODAL_ALLOWED: &[(&str, &str)] = &[];

/// The message argument of the call whose severity sits at `text[from..]`:
/// everything after `Severity::X,` up to the first comma or closing bracket at
/// depth zero, with string literals skipped while scanning. `None` when the
/// call ends first.
fn message_arg(text: &str) -> Option<&str> {
    let b = text.as_bytes();
    let mut i = text.find(',')? + 1;
    let start = i;
    let mut depth = 0i32;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'r' if text[i..].starts_with("r#\"") || text[i..].starts_with("r\"") => {
                let hashes = text[i + 1..].bytes().take_while(|&c| c == b'#').count();
                let close = format!("\"{}", "#".repeat(hashes));
                let body = i + 2 + hashes;
                i = text[body..]
                    .find(&close)
                    .map_or(b.len(), |k| body + k + close.len() - 1);
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return Some(&text[start..i]),
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => return Some(&text[start..i]),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The string literals in `expr`, joined, lowercased. Format placeholders stay
/// as written; they hold no modal verb.
fn literal_text(expr: &str, re_lit: &Regex) -> String {
    re_lit
        .captures_iter(expr)
        .map(|c| {
            c.get(1)
                .or(c.get(2))
                .map_or("", |m| m.as_str())
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Which verb in `text` contradicts `severity`, if one does.
fn modal_clash(severity: &str, text: &str, re_should: &Regex, re_must: &Regex) -> Option<String> {
    match severity {
        "Error" | "Fatal" => re_should.find(text).map(|m| m.as_str().to_string()),
        "Warning" => re_must.find(text).map(|m| m.as_str().to_string()),
        _ => None,
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| {
        eprintln!("cannot read {}: {e}", p.display());
        std::process::exit(2);
    })
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| {
            eprintln!("cannot list {}: {e}", dir.display());
            std::process::exit(2);
        })
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let ds_path = root
        .join("corpus/epubcheck/src/main/java/com/adobe/epubcheck/messages/DefaultSeverities.java");
    if !ds_path.is_file() {
        eprintln!("epubcheck sources not found at {}", ds_path.display());
        eprintln!("this needs the corpus submodule checked out");
        std::process::exit(2);
    }

    // epubcheck's table: OPF_004e -> "OPF-004e" -> "Warning".
    let re_sev = Regex::new(r"MessageId\.([A-Z]+)_([0-9]+[a-z]?),\s*Severity\.([A-Z]+)").unwrap();
    let mut theirs: BTreeMap<String, String> = BTreeMap::new();
    for c in re_sev.captures_iter(&read(&ds_path)) {
        let s = &c[3];
        theirs.insert(
            format!("{}-{}", &c[1], &c[2]),
            format!("{}{}", &s[..1], s[1..].to_lowercase()),
        );
    }

    // Our constants: name -> id, with the id's first `_` folded to `-`
    // (`HTM_060a` is spelled the way epubcheck prints it).
    let re_const =
        Regex::new(r#"pub const ([A-Z0-9_]+): &str = "([A-Z]+[-_][0-9]+[a-z]?)""#).unwrap();
    let mut consts: BTreeMap<String, String> = BTreeMap::new();
    for c in re_const.captures_iter(&read(&root.join("src/ids.rs"))) {
        consts.insert(c[1].to_string(), c[2].replacen('_', "-", 1));
    }

    let re_name = Regex::new(r"\b([A-Z]{3}_[0-9]{3}[A-Z]?)\b").unwrap();
    let re_severity = Regex::new(r"Severity::([A-Za-z]+)").unwrap();
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);

    let re_lit = Regex::new(r##"r#*"((?s:.*?))"#*|"((?s:(?:[^"\\]|\\.)*))""##).unwrap();
    let re_should = Regex::new(
        r"\b(should|not recommended|recommended|discouraged|encouraged|advised|advises)\b",
    )
    .unwrap();
    let re_must = Regex::new(r"\bmust\b").unwrap();

    // (id, severity) -> first site seen.
    let mut ours: BTreeMap<(String, String), String> = BTreeMap::new();
    // Every site, for the modal check: (site, id, severity, clash).
    let mut modal: Vec<(String, String, String, String)> = Vec::new();
    let mut modal_read = 0usize;
    let mut modal_unread = 0usize;
    let list_unread = std::env::args().any(|a| a == "--unread");
    for f in &files {
        if f.ends_with("src/ids.rs") {
            continue;
        }
        let text = read(f);
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.starts_with("#[cfg(test)]") {
                break;
            }
            if line.trim_start().starts_with("//") {
                continue;
            }
            for c in re_name.captures_iter(line) {
                let Some(id) = consts.get(&c[1]) else {
                    continue;
                };
                let end = (i + 3).min(lines.len());
                let window = lines[i..end].join("\n");
                if let Some(s) = re_severity.captures(&window) {
                    let rel = f.strip_prefix(&root).unwrap_or(f).display().to_string();
                    let site = format!("{rel}:{}", i + 1);
                    ours.entry((id.clone(), s[1].to_string()))
                        .or_insert_with(|| site.clone());
                    // The call's remainder, from the severity on; 40 lines is
                    // more than any message argument here spans.
                    let tail_end = (i + 40).min(lines.len());
                    let tail = lines[i..tail_end].join("\n");
                    let from = tail.find(&s[0]).unwrap_or(0) + s[0].len();
                    let text = message_arg(&tail[from..])
                        .map(|e| literal_text(e, &re_lit))
                        .unwrap_or_default();
                    if text.trim().is_empty() {
                        modal_unread += 1;
                        if list_unread {
                            println!("unread  {id:10} {:7} {site}", &s[1]);
                        }
                    } else {
                        modal_read += 1;
                        if let Some(word) = modal_clash(&s[1], &text, &re_should, &re_must) {
                            modal.push((site, id.clone(), s[1].to_string(), word));
                        }
                    }
                }
            }
        }
    }

    let allowed: BTreeSet<(&str, &str)> = ALLOWED.iter().map(|(i, s, _)| (*i, *s)).collect();
    let mut used: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut bad = 0;
    for ((id, sev), site) in &ours {
        let Some(want) = theirs.get(id) else { continue };
        if sev == want {
            continue;
        }
        if let Some(k) = allowed.iter().find(|(i, s)| i == id && s == sev) {
            used.insert(*k);
            continue;
        }
        bad += 1;
        println!("{id:10} epubcheck={want:9} ours={sev:9} {site}");
    }
    for (id, sev, _) in ALLOWED {
        if !used.contains(&(*id, *sev)) {
            bad += 1;
            println!("{id:10} ALLOWED as {sev} but no site emits it any more - drop the entry");
        }
    }
    let checked = ours
        .keys()
        .filter(|(id, _)| theirs.contains_key(id))
        .count();
    println!(
        "{checked} (id, severity) emission pairs checked against DefaultSeverities, \
         {} allowed on purpose, {bad} unexplained",
        used.len()
    );

    // The Schematron rules carry their message in the `.sch` file, not in
    // `src/`, with the severity in `role` (none means error: the callers'
    // `unwrap_or(Severity::Error)`).
    let re_role = Regex::new(r#"\brole="(\w+)""#).unwrap();
    let re_tag = Regex::new(r"<[^>]+>").unwrap();
    for name in ["package.sch", "xhtml.sch"] {
        let path = root.join("schemas").join(name);
        let text = read(&path);
        for kind in ["assert", "report"] {
            let re_check = Regex::new(&format!(
                r"(?s)<(?:sch:)?{kind}\b([^>]*)>(.*?)</(?:sch:)?{kind}>"
            ))
            .unwrap();
            for c in re_check.captures_iter(&text) {
                let sev = match re_role.captures(&c[1]).map(|r| r[1].to_string()) {
                    None => "Error".to_string(),
                    Some(r) => format!("{}{}", r[..1].to_uppercase(), &r[1..]),
                };
                let body = re_tag.replace_all(&c[2], " ").to_lowercase();
                let start = c.get(0).map_or(0, |m| m.start());
                let site = format!("schemas/{name}:{}", text[..start].lines().count() + 1);
                modal_read += 1;
                if let Some(word) = modal_clash(&sev, &body, &re_should, &re_must) {
                    modal.push((site, "schematron".to_string(), sev, word));
                }
            }
        }
    }

    let mut modal_bad = 0;
    let mut modal_used: BTreeSet<&str> = BTreeSet::new();
    for (site, id, sev, word) in &modal {
        if let Some((s, _)) = MODAL_ALLOWED.iter().find(|(s, _)| s == site) {
            modal_used.insert(s);
            continue;
        }
        modal_bad += 1;
        println!("{id:10} {sev:7} message says \"{word}\"  {site}");
    }
    for (s, _) in MODAL_ALLOWED {
        if !modal_used.contains(s) {
            modal_bad += 1;
            println!("{s}: MODAL_ALLOWED but no longer clashes there - drop the entry");
        }
    }
    println!(
        "{modal_read} message sites read for their modal verb, {modal_unread} not readable \
         here (no literal in the argument), {} allowed on purpose, {modal_bad} unexplained",
        modal_used.len()
    );
    if bad > 0 || modal_bad > 0 {
        std::process::exit(1);
    }
}
