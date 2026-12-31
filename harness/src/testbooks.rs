//! Does each epub-test-books book get the verdict its set expects?
//!
//! **Why this exists.** epub-test-books' sets each settle one clause and name
//! the verdict a validator that follows the specification gives. We used to
//! learn of a disagreement only when that project re-measured after our
//! release and sent a note. From its v0.11.1, `books/index.json` carries the
//! fields a program needs to do that check on every commit instead:
//! `expected_verdict` (`valid` / `invalid`) and `marked.epubveri`, the
//! differences that project already records against us.
//!
//! **How.** For every entry, run the CLI exactly as the sets' READMEs record
//! it, `epubveri -i <book> -u --advisory`, and read the verdict off the exit
//! code (0 valid, 1 invalid; anything else fails the run). A difference
//! fails the run unless `marked.epubveri` holds the matching mark: `missed`
//! when we say valid to an invalid book, `wrong error` the other way round.
//! `intended` (from its v0.12.0) covers either direction: the text decides
//! one way and we differ on purpose, as with an underscore in a host name.
//! The CLI rather than `validate_path`, because the exit code is the contract
//! the index states and the thing a user's script reads.
//!
//! **A mark we no longer earn** (marked, but the verdict now agrees) is
//! printed and does not fail: it means a fix landed, and the mark is that
//! project's to drop, not a fault here.
//!
//! **Accessibility.** From its v0.19.0 a set under `epub-a11y-*` also has
//! `accessibility.expected`, the ids `--accessibility` should report. Those
//! books get a second run, with `--accessibility --format json`, and the ids
//! are compared as a set, extra ones included. `accessibility.marked.epubveri`
//! works as above: `missed` covers an id we do not give, `wrong error` one we
//! should not. Where we have no rule the index names the clause
//! (`sec-page-list`) instead of an id; an id of ours beside a clause name is
//! then allowed until the index names it.
//!
//! **Blind spot.** Outside accessibility, verdicts only. Ids, counts and
//! wording are not compared; the sets' READMEs and `--bin corpus` / `compare`
//! own those questions.
//!
//! Usage:
//!     `… --bin testbooks -- <epub-test-books checkout> <epubveri binary>`
//!
//! Exit 0 when every book agrees or is marked, 1 otherwise, 2 on bad input.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

struct Book {
    book: String,
    epub: String,
    expected: String,
    marks: Vec<String>,
    /// The expected accessibility ids and their marks, for the sets that
    /// have them.
    accessibility: Option<(BTreeSet<String>, Vec<String>)>,
}

/// What one book gave: the EPUB verdict, and the accessibility ids if asked.
type Got = (&'static str, Option<BTreeSet<String>>);

fn die(msg: String) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

fn load(root: &Path) -> Vec<Book> {
    let p = root.join("books/index.json");
    let text = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| die(format!("cannot read {}: {e}", p.display())));
    let v: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| die(format!("{}: {e}", p.display())));
    let books = v["books"]
        .as_array()
        .unwrap_or_else(|| die(format!("{}: no `books` array", p.display())));
    books
        .iter()
        .map(|b| {
            let s = |k: &str| {
                b[k].as_str().map(str::to_owned).unwrap_or_else(|| {
                    die(format!("{}: an entry has no string `{k}`", p.display()))
                })
            };
            let expected = s("expected_verdict");
            if expected != "valid" && expected != "invalid" {
                die(format!("{}: expected_verdict {expected:?}", s("book")));
            }
            let list = |v: &Value, what: &str| -> Vec<String> {
                v.as_array()
                    .unwrap_or_else(|| die(format!("{}: no {what} list", s("book"))))
                    .iter()
                    .filter_map(|m| m.as_str().map(str::to_owned))
                    .collect()
            };
            let marks = list(&b["marked"]["epubveri"], "marked.epubveri");
            // `null` is every other set. A missing key is an index this
            // reader does not understand, which must not pass as "none".
            let a = b
                .get("accessibility")
                .unwrap_or_else(|| die(format!("{}: no accessibility field", s("book"))));
            let accessibility = (!a.is_null()).then(|| {
                let expected = list(&a["expected"], "accessibility.expected");
                let marks = list(&a["marked"]["epubveri"], "accessibility.marked.epubveri");
                (expected.into_iter().collect(), marks)
            });
            Book {
                book: s("book"),
                epub: s("epub"),
                expected,
                marks,
                accessibility,
            }
        })
        .collect()
}

/// `Ok(verdict)` or `Err(description)` for an exit code that is neither.
fn run(binary: &Path, book: &Path) -> Result<&'static str, String> {
    let out = Command::new(binary)
        .arg("-i")
        .arg(book)
        .args(["-u", "--advisory"])
        .output()
        .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
    match out.status.code() {
        Some(0) => Ok("valid"),
        Some(1) => Ok("invalid"),
        c => Err(format!("exit {c:?}")),
    }
}

/// The ids `--accessibility` reports. Its absence from the report is an
/// error, not "no finding".
fn run_accessibility(binary: &Path, book: &Path) -> Result<BTreeSet<String>, String> {
    let out = Command::new(binary)
        .arg("-i")
        .arg(book)
        .args(["--accessibility", "--format", "json"])
        .output()
        .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("JSON report: {e}"))?;
    let a = &v["inputs"][0]["accessibility"];
    if a["checked"] != true {
        return Err("no accessibility result in the JSON report".into());
    }
    a["findings"]
        .as_array()
        .ok_or("no accessibility.findings in the JSON report")?
        .iter()
        .map(|f| {
            f["code"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "an accessibility finding has no code".into())
        })
        .collect()
}

/// The marks a difference in accessibility ids needs, empty when they agree.
fn accessibility_marks(expected: &BTreeSet<String>, got: &BTreeSet<String>) -> Vec<&'static str> {
    let mut needs = Vec::new();
    if !expected.is_subset(got) {
        needs.push("missed");
    }
    let names_a_clause = expected.iter().any(|e| !e.starts_with("A11Y-"));
    if !got.is_subset(expected) && !names_a_clause {
        needs.push("wrong error");
    }
    needs
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [root, binary] = args.as_slice() else {
        die("usage: testbooks <epub-test-books checkout> <epubveri binary>".into());
    };
    if !binary.is_file() {
        die(format!("no epubveri binary at {}", binary.display()));
    }
    let books = load(root);

    // Every core but two (R1), at least one.
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(2).max(1))
        .unwrap_or(1);
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<Result<Got, String>>> = vec![None; books.len()];
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(b) = books.get(i) else { break };
                        let path = root.join(&b.book);
                        let got = run(binary, &path).and_then(|verdict| {
                            let ids = b
                                .accessibility
                                .as_ref()
                                .map(|_| run_accessibility(binary, &path))
                                .transpose()?;
                            Ok((verdict, ids))
                        });
                        mine.push((i, got));
                    }
                    mine
                })
            })
            .collect();
        for h in handles {
            for (i, r) in h.join().expect("worker panicked") {
                results[i] = Some(r);
            }
        }
    });

    let (mut failed, mut marked, mut stale) = (Vec::new(), 0, Vec::new());
    let mut differing = Vec::new();
    let (mut a11y, mut a11y_marked, mut a11y_failed) = (0, 0, 0);
    for (b, r) in books.iter().zip(results) {
        let (got, ids) = match r.expect("every book ran") {
            Ok(v) => v,
            Err(e) => {
                failed.push(format!("{} [{}]: {e}", b.book, b.epub));
                continue;
            }
        };
        if let (Some((expected, marks)), Some(ids)) = (&b.accessibility, &ids) {
            a11y += 1;
            let needs = accessibility_marks(expected, ids);
            if needs.is_empty() {
                if !marks.is_empty() {
                    stale.push(format!(
                        "{} [{}]: accessibility marked {marks:?}",
                        b.book, b.epub
                    ));
                }
            } else if needs
                .iter()
                .all(|n| marks.iter().any(|m| m == n || m == "intended"))
            {
                a11y_marked += 1;
            } else {
                a11y_failed += 1;
                differing.push(format!(
                    "{} [{}]: accessibility expected {expected:?}, got {ids:?} \
                     (would be marked {needs:?})",
                    b.book, b.epub
                ));
            }
        }
        let mark = if got == "valid" {
            "missed"
        } else {
            "wrong error"
        };
        if got == b.expected {
            if !b.marks.is_empty() {
                stale.push(format!("{} [{}]: marked {:?}", b.book, b.epub, b.marks));
            }
        } else if b.marks.iter().any(|m| m == mark || m == "intended") {
            marked += 1;
        } else {
            failed.push(format!(
                "{} [{}]: expected {}, got {got} (would be marked {mark:?})",
                b.book, b.epub, b.expected
            ));
        }
    }

    println!(
        "{} books: {} agree, {marked} differ and are marked, {} fail",
        books.len(),
        books.len() - marked - failed.len(),
        failed.len()
    );
    println!(
        "{a11y} with accessibility results: {} agree, {a11y_marked} differ and are marked, \
         {a11y_failed} fail",
        a11y - a11y_marked - a11y_failed
    );
    failed.append(&mut differing);
    for s in &stale {
        println!("  mark no longer earned (theirs to drop): {s}");
    }
    for f in &failed {
        println!("  FAIL {f}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_differences_need_the_matching_mark() {
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let needs = |e: &[&str], g: &[&str]| accessibility_marks(&set(e), &set(g));
        assert!(needs(&[], &[]).is_empty());
        assert!(needs(&["A11Y-101"], &["A11Y-101"]).is_empty());
        assert_eq!(needs(&["A11Y-101"], &[]), ["missed"]);
        assert_eq!(needs(&[], &["A11Y-101"]), ["wrong error"]);
        assert_eq!(
            needs(&["A11Y-101"], &["A11Y-102"]),
            ["missed", "wrong error"]
        );
        // A clause name stands for a rule we do not have, or have since.
        assert_eq!(needs(&["sec-page-list"], &["A11Y-009"]), ["missed"]);
    }
}
