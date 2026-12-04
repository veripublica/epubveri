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
//! **Blind spot.** Verdicts only. Ids, counts and wording are not compared;
//! the sets' READMEs and `--bin corpus` / `compare` own those questions.
//!
//! Usage:
//!     `… --bin testbooks -- <epub-test-books checkout> <epubveri binary>`
//!
//! Exit 0 when every book agrees or is marked, 1 otherwise, 2 on bad input.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

struct Book {
    book: String,
    epub: String,
    expected: String,
    marks: Vec<String>,
}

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
            let marks = b["marked"]["epubveri"]
                .as_array()
                .unwrap_or_else(|| die(format!("{}: no marked.epubveri list", s("book"))))
                .iter()
                .filter_map(|m| m.as_str().map(str::to_owned))
                .collect();
            Book {
                book: s("book"),
                epub: s("epub"),
                expected,
                marks,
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
    let mut results: Vec<Option<Result<&'static str, String>>> = vec![None; books.len()];
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(b) = books.get(i) else { break };
                        mine.push((i, run(binary, &root.join(&b.book))));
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
    for (b, r) in books.iter().zip(results) {
        let got = match r.expect("every book ran") {
            Ok(v) => v,
            Err(e) => {
                failed.push(format!("{} [{}]: {e}", b.book, b.epub));
                continue;
            }
        };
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
