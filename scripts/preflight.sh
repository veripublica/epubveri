#!/usr/bin/env bash
#
# Pre-flight for a release: run everything CI will run, plus everything that
# has ever gone wrong here, BEFORE the tag exists.
#
# WHY THIS EXISTS. Every guard in the publish workflows fires *after* the tag
# is pushed. That is the wrong side of the irreversible step: crates.io never
# lets a version number be reused, and a half-failed release is noisy to
# unpick. On 0.9.2 the lockfile was left behind by the version bump and
# `cargo test --workspace --locked` — the exact command the crates.io publish
# guard runs — failed locally. Had it not been run by hand, it would have
# failed on the tagged commit, in public. Nothing here is new logic; it is the
# CI guards plus this project's own history, moved to before the tag.
#
# Usage:
#   scripts/preflight.sh              # check the version in Cargo.toml
#   scripts/preflight.sh 0.9.3        # check a version you are about to bump to
#   SKIP_SLOW=1 scripts/preflight.sh  # skip corpus/hostile/shelf
#
# Exit 0 = safe to `git push origin main vX.Y.Z`. Every check runs even after
# one fails, so a single pass gives the whole list rather than the first item.

set -uo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

PASS=0
FAIL=0
declare -a FAILED

# Every step ends in ok, bad or skip, so the seconds since the previous one
# are that step's time, including the steps that are not run through
# `check`. Printed so a slow pre-flight says which step to work on
# (2026-10-08: nothing had ever been timed).
STEP_T=$SECONDS
took() { local d=$((SECONDS - STEP_T)); STEP_T=$SECONDS; printf '  \033[2m[%ds]\033[0m' "$d"; }
ok()   { printf '  \033[32mok\033[0m    %s' "$1"; took; echo; PASS=$((PASS + 1)); }
bad()  { printf '  \033[31mFAIL\033[0m  %s' "$1"; took; echo; FAIL=$((FAIL + 1)); FAILED+=("$1"); }
skip() { printf '  --    %s' "$1"; took; echo; }
head_() { printf '\n\033[1m%s\033[0m\n' "$1"; }

# check <label> <command...> - runs it, keeps going either way.
check() {
  local label="$1"; shift
  local out
  if out=$("$@" 2>&1); then ok "$label"; else
    bad "$label"
    printf '%s\n' "$out" | tail -15 | sed 's/^/        /'
  fi
}

command -v jq >/dev/null || { echo "preflight needs jq (same as the release workflows)"; exit 2; }

# ---------------------------------------------------------------- versions --
head_ "Version"

META=$(cargo metadata --no-deps --format-version 1 2>/dev/null)
CRATE_V=$(jq -e -r '.packages[] | select(.name == "epubveri") | .version' <<< "$META" 2>/dev/null) || CRATE_V=""
WASM_V=$(jq -e -r '.packages[] | select(.name == "epubveri-wasm") | .version' <<< "$META" 2>/dev/null) || WASM_V=""
VERSION="${1:-$CRATE_V}"

if [ -z "$CRATE_V" ] || [ -z "$WASM_V" ]; then
  bad "cargo metadata reported both package versions"
else
  echo "  target version: $VERSION   (crate $CRATE_V, wasm $WASM_V)"
  # The same comparison publish-crate.yml makes against the tag - made here,
  # where the fix is still free.
  [ "$VERSION" = "$CRATE_V" ] && ok "Cargo.toml matches the target version" \
    || bad "Cargo.toml is $CRATE_V, expected $VERSION"
  [ "$VERSION" = "$WASM_V" ] && ok "epubveri-wasm/Cargo.toml matches" \
    || bad "epubveri-wasm/Cargo.toml is $WASM_V, expected $VERSION"
fi

grep -q "^## \[$VERSION\]" CHANGELOG.md \
  && ok "CHANGELOG.md has a [$VERSION] section" \
  || bad "CHANGELOG.md has no [$VERSION] section"

# Added 2026-10-14: epublift (and epubsana's browser build) load the npm
# package's wasm-bindgen glue through a hand-written loader instead of a
# `--target web` build. That loader breaks if wasm-bindgen renames
# `__wbg_set_wasm` / `__wbindgen_start` or the import-module name, and the
# promise we made them is a line in the release notes whenever it moves.
# So a wasm-bindgen move since the previous tag needs the CHANGELOG section
# to say so.
PREV_TAG=$(git tag --sort=-v:refname | grep -vFx "v$VERSION" | head -1)
wbg_version() { awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print; exit }'; }
WBG_NOW=$(wbg_version < Cargo.lock)
WBG_PREV=$(git show "$PREV_TAG:Cargo.lock" 2>/dev/null | wbg_version)
if [ -z "$WBG_NOW" ] || [ -z "$WBG_PREV" ]; then
  bad "could not read wasm-bindgen from Cargo.lock (now '$WBG_NOW', $PREV_TAG '$WBG_PREV')"
elif [ "$WBG_NOW" = "$WBG_PREV" ]; then
  ok "wasm-bindgen unchanged since $PREV_TAG ($WBG_NOW)"
elif awk -v v="$VERSION" '$0 ~ "^## \\[" { s = index($0, "[" v "]") > 0; next } s' CHANGELOG.md \
     | grep -q "wasm-bindgen"; then
  ok "wasm-bindgen $WBG_PREV → $WBG_NOW, and the CHANGELOG section says so"
else
  bad "wasm-bindgen moved $WBG_PREV → $WBG_NOW since $PREV_TAG; say so in the [$VERSION] CHANGELOG section (epublift's loader depends on the glue)"
fi

# Reminder rather than a check: no script can tell whether the notes are
# complete. 0.9.2's omitted the whole hostile suite, the largest thing in it.
echo "  note: read \`git log v<prev>..HEAD\` against the CHANGELOG section by eye —"
echo "        0.9.2 shipped with its biggest item (the hostile suite) unmentioned."

# The plugin gate before the tag is a check now (see "Plugins" below). The one
# after the tag cannot be: it needs the published assets.
echo "  note: once the assets exist, scripts/release-verify.sh runs the plugin"
echo "        gate against them (scripts/plugin-ab.py --published)"

# ------------------------------------------------------------------ hygiene --
head_ "Tree hygiene"

if [ -z "$(git status --porcelain)" ]; then
  ok "working tree clean (build.rs stamps .dirty from untracked files too)"
  TREE_CLEAN=1
else
  bad "working tree dirty — 0.7.6 shipped as 0.7.6+45ae97a.dirty this way"
  git status --short | sed 's/^/        /'
  TREE_CLEAN=0
fi

# iCloud conflict copies: shipped into the 0.7.2 npm tarball, and on
# 2026-08-03 one inside .git/refs broke `git fetch` outright.
# The suffix iCloud adds is " N" at the END of the stem — "Cargo 2.toml",
# "refs 2" — so the digits must sit immediately before the final extension,
# and that extension must be a plain one. Matching " N." anywhere instead
# flagged `scratchpad/epubveri 0.14.2 re-run.pdf` on 2026-09-21 and held up a
# release for a file that was exactly what it looked like.
# `corpus/` is pruned with `target/`: it is vendored third-party material,
# and epubcheck's own fixtures include files deliberately named
# `content 001.xhtml` to test filenames with spaces. Scanning someone else's
# checkout for our sync damage only produces noise.
CONFLICTS=$(find . \( -path ./target -o -path ./corpus \) -prune -o -type f -print 2>/dev/null \
  | grep -E '/[^/]* [0-9]+(\.[A-Za-z0-9]+)?$' || true)
if [ -z "$CONFLICTS" ]; then
  ok "no iCloud sync-conflict copies"
else
  bad "iCloud sync-conflict copies present"
  printf '%s\n' "$CONFLICTS" | sed 's/^/        /'
fi

if git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null; then
  bad "tag v$VERSION already exists locally"
else
  ok "tag v$VERSION is free locally"
fi

# A broken ref makes this fail, which is how the .git conflict copy surfaced.
if git fetch --quiet origin 2>/dev/null; then
  ok "git fetch works"
  BEHIND=$(git rev-list --count HEAD..origin/main 2>/dev/null || echo "?")
  [ "$BEHIND" = "0" ] && ok "local main is not behind origin" \
    || bad "local main is $BEHIND commit(s) behind origin/main"
else
  bad "git fetch failed — check .git/refs for conflict copies"
fi

# ------------------------------------------------------------- already out? --
head_ "Registries"

UA="epubveri-release (github.com/veripublica/epubveri)"
if curl -sf -H "User-Agent: $UA" "https://crates.io/api/v1/crates/epubveri/$VERSION" >/dev/null 2>&1; then
  bad "crates.io already has $VERSION — a version number can never be reused"
else
  ok "crates.io does not have $VERSION yet"
fi

NPM_V=$(curl -s "https://registry.npmjs.org/@veripublica/epubveri-wasm" 2>/dev/null | jq -r '.versions | keys[]' 2>/dev/null | grep -Fx "$VERSION" || true)
[ -z "$NPM_V" ] && ok "npm does not have $VERSION yet" \
  || bad "npm already has $VERSION"

# ------------------------------------------------------------------- build --
head_ "Build gates (what CI runs)"

# --locked is the one that bit on 0.9.2: a version bump does not update
# Cargo.lock, and this is the publish guard's exact command.
check "cargo test --workspace --locked" cargo test --workspace --locked
check "cargo fmt --check" cargo fmt --check
# `--all-features --locked` added 2026-09-10 to match `ci.yml` exactly. They
# had drifted apart, and in the direction that matters least helpfully: the
# pre-flight — the thing that runs *before* the irreversible upload — was the
# looser of the two, so a lint CI would catch could reach a tagged commit.
check "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings" \
  cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
check "wasm32-unknown-unknown build" \
  cargo build --release -p epubveri-wasm --target wasm32-unknown-unknown
# Added 2026-08-22: nothing ran rustdoc, here or in CI, so a doc link to a
# private item or a bare URL failed silently and shipped. Six were found the
# first time this was run, one of them written the same day. It also compiles
# every ``` block as a doctest, which is how an indented shell snippet in a
# harness header got caught pretending to be Rust.
check "cargo doc (no broken links)" \
  env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# Added 2026-10-17: CI's `audit` job runs on the push to main, so it judged
# 0.29.0 only after the tag was out, and it was red — three advisories on
# zip 8.6.0 had entered the database since 0.28.0's run, and the note that
# kept zip 8 had checked yanked status and never run this. The database
# changes without our tree changing, so run it every time; a missing
# cargo-audit is a failure, not a skip.
if command -v cargo-audit >/dev/null; then
  check "cargo audit (advisory database fetched now)" cargo audit --file Cargo.lock
else
  bad "cargo audit is not installed — cargo install cargo-audit --locked"
fi

# Added 2026-11-29: 0.51.0 and 0.51.1 shipped on zip 9.8.1 although 9.9.0 had
# been out for 13 hours, because nothing in the release looked at dependency
# versions: `cargo update -w` moves only the workspace crates, and `cargo
# audit` asks about advisories, not about targets. The family's line
# (RELEASING.md §1, conventions 2026-11-29): `family-deps.py --targets
# epubveri --check` exits 1 while an update round is open and the lock misses
# one of its targets, and 0 with no round open. A missing tool is a failure,
# like cargo-audit, because then nobody looked.
FAMILY_DEPS="$ROOT/../veripublica/tools/family-deps.py"
if [ ! -f "$FAMILY_DEPS" ]; then
  bad "dependency targets: $FAMILY_DEPS not found — nobody checked the round"
elif DEPS_OUT=$(python3 -I "$FAMILY_DEPS" --targets epubveri --check 2>&1); then
  ok "dependency targets: $(printf '%s\n' "$DEPS_OUT" | tail -1)"
else
  bad "dependency targets: the open round's targets are not all in the lock"
  printf '%s\n' "$DEPS_OUT" | tail -15 | sed 's/^/        /'
fi

# The published MSRV, checked here as well as in CI — because this is the
# promise that reaches crates.io, and crates.io is the irreversible step this
# whole script exists for. CI's `msrv` job runs on the push to main, which
# races the tag; this runs before either.
#
# The floor is read from Cargo.toml rather than written here, for the same
# reason the CI job reads it: a second copy of the number is a second thing to
# drift. A missing toolchain is a `skip`, not a failure — it is a fact about
# this machine, not about the release — but the line says so out loud, because
# a check that quietly does not run is worse than one that is absent.
MSRV=$(grep -m1 '^rust-version' Cargo.toml | cut -d'"' -f2)
if [ -z "$MSRV" ]; then
  bad "no rust-version in Cargo.toml — the MSRV promise is unverifiable"
elif rustup run "$MSRV" rustc -V >/dev/null 2>&1; then
  check "compiles at the declared MSRV ($MSRV)" \
    rustup run "$MSRV" cargo check --workspace --locked
else
  skip "MSRV $MSRV not installed here — \`rustup toolchain install $MSRV\` (CI still gates it)"
fi

# ----------------------------------------------------------------- package --
head_ "Package contents"

# `cargo package` refuses on a dirty tree, so without this guard one root
# cause (an uncommitted file) would raise two alarms and the second would
# read as an unrelated packaging problem.
if [ "$TREE_CLEAN" = "0" ]; then
  skip "package contents — needs a clean tree; fix the dirty-tree failure first"
elif PKG=$(cargo package --list --locked 2>/dev/null) && [ -n "$PKG" ]; then
  ok "cargo package --list succeeded ($(wc -l <<< "$PKG" | tr -d ' ') files)"
  STRAY=$(grep -E " [0-9]+(\.|$)|\.py$" <<< "$PKG" || true)
  [ -z "$STRAY" ] && ok "no conflict copies or Python in the package" || {
    bad "stray files would ship"
    printf '%s\n' "$STRAY" | sed 's/^/        /'
  }
else
  bad "cargo package --list failed"
  cargo package --list --locked 2>&1 | tail -8 | sed 's/^/        /'
fi

# ------------------------------------------------------------- instruments --
if [ "${SKIP_SLOW:-}" = "1" ]; then
  head_ "Instruments (skipped: SKIP_SLOW=1)"
else
  head_ "Instruments"

  # The shelf, as conventions keeps it (veripublica/PROTOCOL.md R1, FAMILY.md
  # "Files"): locked on the Veripublica disk, read only through a fresh copy in
  # an unsynced temporary folder whose MANIFEST checks, deleted afterwards. A
  # disk that is not mounted fails the pre-flight: the shelf is the only
  # instrument with real books, and its absence must never pass quietly.
  CORPUS_ROOT="${VERIPUBLICA_CORPUS:-/Volumes/Veripublica/corpus}"
  SHELF_COPY=""
  if [ ! -d "$CORPUS_ROOT/ebook-shelf" ]; then
    bad "shelf: $CORPUS_ROOT/ebook-shelf is not there — mount the Veripublica disk"
  else
    SHELF_COPY=$(mktemp -d "${TMPDIR:-/tmp}/epubveri-preflight-shelf.XXXXXX")
    trap 'rm -rf "$SHELF_COPY"' EXIT
    if cp -R "$CORPUS_ROOT/ebook-shelf/." "$SHELF_COPY/" \
       && (cd "$SHELF_COPY" && shasum -a 256 -c MANIFEST.sha256 --quiet >/dev/null 2>&1); then
      ok "shelf: copied and checked ($(find "$SHELF_COPY" -name '*.epub' | wc -l | tr -d ' ') books)"
    else
      bad "shelf: the copy does not match its MANIFEST.sha256"
      SHELF_COPY=""
    fi
  fi

  # Non-empty is asserted, not assumed: an early "corpus identical before and
  # after" once compared two empty files.
  if CORPUS=$(cargo run --release -q -p epubveri-harness --bin corpus 2>&1) && [ -n "$CORPUS" ]; then
    ok "corpus ran and produced output"
    grep -E "recall|FALSE POSITIVES" <<< "$CORPUS" | sed 's/^/        /'
    echo "        ^ compare against the previous release by eye"
  else
    bad "corpus produced nothing — it cannot answer 'no change' from an empty run"
  fi

  # W3C's conformance suite. Cheap (~9 s, no JVM) and it sees a part of the
  # format the other two instruments do not reach at all: no book on the shelf
  # carries a media overlay, a rendition:layout spine override, or a viewport
  # meta in more than one file, and the corpus fixtures each trip exactly one
  # rule. Seven defects on its first run were invisible to both.
  #
  # The clone is gitignored, so its absence is a setup gap and not a release
  # blocker - but a *silent* absence would be the same mistake the shelf block
  # above exists to avoid.
  EPUB_TESTS="${EPUB_TESTS_DIR:-corpus/epub-tests}"
  if [ -d "$EPUB_TESTS/tests" ]; then
    if ET=$(cargo run --release -q -p epubveri-harness --bin epubtests 2>&1) && [ -n "$ET" ]; then
      ok "epub-tests ran and produced output"
      grep -E "^packaged|^  (VALID|INVALID) " <<< "$ET" | sed 's/^/        /'
      echo "        ^ these are conformance tests: most are meant to be valid,"
      echo "        so a rise in INVALID is more likely ours than W3C's"
      # The counts alone cannot say *which* book moved: one run printed 163/46
      # and every rerun 164/45, with nothing left to look at (2026-11-30). So
      # each run's per-publication lines are kept and compared with the last.
      ET_LAST="$(jq -r .target_directory <<< "$META")/epubtests-last.txt"
      ET_NOW=$(sed -n '/^-- we call these INVALID/,/^$/p' <<< "$ET")
      if [ -f "$ET_LAST" ] && ! ET_DIFF=$(diff "$ET_LAST" - <<< "$ET_NOW"); then
        echo "        changed since the last run (publication, ids):"
        grep '^[<>]' <<< "$ET_DIFF" | sed 's/^/          /'
      fi
      printf '%s\n' "$ET_NOW" > "$ET_LAST"
    else
      bad "epub-tests produced nothing - an empty run cannot answer anything"
    fi
  else
    skip "epub-tests not cloned ($EPUB_TESTS) - W3C's conformance suite is absent"
    echo "        git clone --depth 1 https://github.com/w3c/epub-tests.git corpus/epub-tests"
  fi

  # epub-test-books' expected verdicts at the commit CI pins, read out of
  # ci.yml so the two cannot differ. CI runs this only once the commits are
  # pushed, so at 0.60.0 a pin that lagged behind our own change showed after
  # the tag. The commit comes from the USB disk image when it has it, from
  # GitHub when it does not; a pin that cannot be read or fetched fails.
  check "testbooks (epub-test-books at CI's pinned commit)" \
    bash -c '
      set -eo pipefail
      pin=$(grep -A3 "repository: veripublica/epub-test-books" .github/workflows/ci.yml \
        | sed -nE "s/^ *ref: ([0-9a-f]{40}).*/\1/p")
      [ -n "$pin" ] || { echo "no 40-digit pin found in ci.yml"; exit 1; }
      dir=$(mktemp -d "${TMPDIR:-/tmp}/epubveri-preflight-testbooks.XXXXXX")
      trap "rm -rf \"$dir\"" EXIT
      repo=/Volumes/epub-test-books/latest-release
      if ! git -C "$repo" cat-file -e "$pin^{commit}" 2>/dev/null; then
        repo="$dir/clone"
        git init -q "$repo"
        git -C "$repo" fetch -q --depth 1 \
          https://github.com/veripublica/epub-test-books.git "$pin"
      fi
      mkdir "$dir/books-at-pin"
      git -C "$repo" archive "$pin" | tar -x -C "$dir/books-at-pin"
      cargo build --release -q --bin epubveri
      echo "pin $pin"
      cargo run --release -q -p epubveri-harness --bin testbooks -- \
        "$dir/books-at-pin" "$1/release/epubveri"
    ' _ "$(jq -r .target_directory <<< "$META")"

  # hostile runs whatever `release/epubveri` sits beside it, so build it from
  # this tree first. Without the build it failed on a fresh target directory
  # (0.61.0's first pre-flight), and worse, it would have passed against a
  # stale binary left by an older build.
  check "hostile (no abort, panic or timeout)" \
    bash -c 'cargo build --release -q --bin epubveri &&
      cargo run --release -q -p epubveri-harness --bin hostile'

  # Same book, same binary, same bytes. Every other instrument compares id
  # sets or counts, which cannot see order, so two separate times a check
  # that walked a hash map shuffled the report between runs of the same
  # book and nothing noticed: 94 of 385 shelf books once, then (2026-10-02)
  # OPF-007, MED-013 and every check over the manifest map. Three runs, since
  # a two-way shuffle repeats itself half the time. epubcheck's fixtures are
  # where the 2026-10-02 cases showed; the shelf, when present, adds real
  # books.
  #
  # Books run in parallel, one worker per performance core (as `compare`
  # does; DETERMINISM_JOBS overrides). The three runs of one book stay in one
  # worker, one after another, so what is compared is unchanged; only
  # different books overlap. Each worker prints exactly one line per book,
  # and a book that printed nothing counts as a failure, so a worker that
  # died cannot pass for a stable book.
  DET_BOOKS="$(jq -r .target_directory <<< "$META")/determinism-books"
  DET_JOBS="${DETERMINISM_JOBS:-$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null || nproc 2>/dev/null || echo 4)}"
  check "determinism (corpus fixtures + shelf + epub-tests, 3 runs each, identical output)" \
    bash -c '
      set -e
      cargo build --release -q --bin epubveri
      bin="$1/release/epubveri"
      rm -rf "$2"
      cargo run --release -q -p epubveri-harness --bin corpus -- --dump-books "$2" >/dev/null 2>&1
      one_book() {
        local f="$1" first="" out h i
        for i in 1 2 3; do
          out=$("$bin" -u --advisory --format json -i "$f" 2>/dev/null || true)
          # Empty output on every run would compare equal; that is a binary
          # that did not run, not a deterministic one.
          if ! printf "%s" "$out" | jq -e .inputs >/dev/null 2>&1; then
            echo "noreport $f"; return
          fi
          h=$(printf "%s" "$out" | cksum)
          if [ -z "$first" ]; then first=$h
          elif [ "$h" != "$first" ]; then echo "unstable $f"; return; fi
        done
        echo "stable $f"
      }
      export -f one_book; export bin
      # One list, counted and run: two `find`s let a folder that changed in
      # between (iCloud conflict copies coming and going) fail the step with
      # every book stable.
      list=$(mktemp)
      find "$2" "$3" "$5" -name "*.epub" -print0 2>/dev/null > "$list"
      n=$(tr -cd "\0" < "$list" | wc -c | tr -d " ")
      res=$(xargs -0 -n 1 -P "$4" bash -c "one_book \"\$1\"" _ < "$list")
      rm -f "$list"
      stable=$(grep -c "^stable " <<< "$res" || true)
      grep "^noreport " <<< "$res" | sed "s/^noreport /no report for: /" || true
      grep "^unstable " <<< "$res" | sed "s/^unstable /differs between runs: /" || true
      unstable=$(grep -c "^unstable " <<< "$res" || true)
      echo "$n books, $unstable unstable, $4 workers"
      [ "$n" -gt 0 ] && [ "$stable" -eq "$n" ]
    ' _ "$(jq -r .target_directory <<< "$META")" "$DET_BOOKS" \
      "${SHELF_DIR_FOR_DETERMINISM:-$SHELF_COPY}" "$DET_JOBS" \
      corpus/epub-tests-packaged

  # Mutation fuzzing, fixed seeds so the gate is deterministic. Two seeds of
  # 3,000 because that is what it takes: with the `scan_references` panic put
  # back, seed 1 first hits it at book 2,270 and seed 2 at book 2,592. Explore
  # beyond this with other seeds by hand; this line only keeps ground taken.
  check "fuzz (seeds 1-2, 3,000 mutated books each, no panic)" \
    bash -c 'for s in 1 2; do cargo run --release -q -p epubveri-harness --bin fuzz -- --seed "$s" --books 3000 || exit 1; done'

  # The per-book shelf diff is `plugin-ab.py` in the Plugins section: it runs
  # this build and the published one on every book, so it needs no snapshot,
  # and every change must be declared in scripts/plugin-ab-expected.txt.

  # Per-book speed against the PREVIOUS RELEASE binary. 0.19.0's notes said
  # "no book got slower", measured against a build that already held its own
  # changes; against 0.18.0 six shelf books were more than 20% slower (worst
  # 0.11 s -> 0.37 s) while the shelf total went down 9% and hid them. So the
  # baseline is the published binary, not a local build, and each book is
  # judged alone. Before the tag, releases/latest *is* the previous release.
  SHELF_DIR="$SHELF_COPY"
  if [ -z "$SHELF_DIR" ]; then
    skip "speed vs previous release: no shelf ($SHELF_DIR)"
  elif ! command -v gh >/dev/null; then
    skip "speed vs previous release: needs gh to fetch the previous binary"
  else
    PREV_TAG=$(gh release view --repo veripublica/epubveri --json tagName --jq .tagName 2>/dev/null)
    TRIPLE=$(rustc -vV | sed -n 's/^host: //p')
    TARGET_DIR=$(jq -r .target_directory <<< "$META")
    PREV_DIR="$TARGET_DIR/prev-release/$PREV_TAG"
    PREV_BIN="$PREV_DIR/epubveri-$TRIPLE/epubveri"
    if [ -z "$PREV_TAG" ]; then
      skip "speed vs previous release: could not read releases/latest"
    elif [ "$PREV_TAG" = "v$VERSION" ]; then
      skip "speed vs previous release: v$VERSION is already latest (run this before the tag)"
    else
      if [ ! -x "$PREV_BIN" ]; then
        mkdir -p "$PREV_DIR"
        gh release download "$PREV_TAG" --repo veripublica/epubveri \
          --pattern "epubveri-$TRIPLE.tar.gz" --dir "$PREV_DIR" --clobber >/dev/null 2>&1 \
          && tar xzf "$PREV_DIR/epubveri-$TRIPLE.tar.gz" -C "$PREV_DIR"
      fi
      if [ ! -x "$PREV_BIN" ] || ! "$PREV_BIN" --version 2>/dev/null | grep -q "^epubveri ${PREV_TAG#v}+"; then
        bad "speed vs previous release: could not get the $PREV_TAG binary for $TRIPLE"
      else
        cargo build --release -q --bin epubveri >/dev/null 2>&1
        cargo build --release -q -p epubveri-harness --bin speed >/dev/null 2>&1
        if SPEED=$("$TARGET_DIR/release/speed" --old "$PREV_BIN" --new "$TARGET_DIR/release/epubveri" "$SHELF_DIR" 2>&1); then
          ok "speed vs $PREV_TAG: no book more than 20% and 10 ms slower"
          grep "whole set" <<< "$SPEED" | sed 's/^/      /'
        else
          bad "speed vs $PREV_TAG: books got slower — profile them before releasing"
          printf '%s\n' "$SPEED" | tail -12 | sed 's/^/        /'
        fi
      fi
    fi
  fi

  # A severity is what moves the verdict, and corpus fixtures do not reach
  # every id: OPF-004/004e/004f were errors here and warnings in epubcheck
  # until 2026-10-07, so a trailing space in `prefix` failed a valid book.
  check "severities match epubcheck's DefaultSeverities" \
    cargo run --release -q -p epubveri-harness --bin severities

  # wasm-pack takes licences from the crate's own folder, so it is a copy.
  check "epubveri-wasm's LICENSE matches the root's" \
    cmp LICENSE epubveri-wasm/LICENSE

  # Every archive and the npm package carry these. A stale list is a dependency
  # whose licence text we ship without.
  check "LICENSE-THIRD-PARTY.txt matches what the packages link" \
    cargo run --release -q -p epubveri-harness --bin notices -- --check

  # docs/COVERAGE.md is generated; a stale one is a published document that
  # disagrees with the code.
  cargo run --release -q -p epubveri-harness --bin coverage >/dev/null 2>&1
  if git diff --quiet docs/COVERAGE.md; then
    ok "docs/COVERAGE.md is up to date"
  else
    bad "docs/COVERAGE.md regenerated differently — commit the regenerated file"
  fi
fi

# ----------------------------------------------------------------- plugins --
# An epubveri release is a change to *running plugin code*: all three plugins
# fetch the binary from our releases, so a release reaches every installed
# copy at once without a plugin release. Two questions, one check each:
#
#   * plugin A/B (scripts/plugin-ab.py): what does each plugin SHOW, per shelf
#     book, with the published binary and with this build, read through the
#     plugin's own envelope parser? Every change must be declared for this
#     version in scripts/plugin-ab-expected.txt, so a release with new checks
#     can be READY while an undeclared change still fails it. The suites
#     cannot see this - they build their own envelope fixtures.
#   * the plugins' own suites, run against this build. These used to be a note
#     here, and a note is something a release can walk past: the Sigil suite
#     failed against every release from 0.15.0 to 0.17.0 (RSC-036 on its test
#     book) and nobody noticed.
#
# A skipped test is a failure too: each suite skips only when it has no binary,
# and we hand it one, so a skip means the suite checked less than it says.
# A missing plugin repository fails; a missing Sigil or calibre is said out
# loud.
head_ "Plugins"

# The plugins moved out of epubveri-plugins in November 2026: Sigil's to
# sigil-plugins (from 0.3.5), both calibre ones to calibre-plugins (from 0.4.6
# and 0.5.4). Nothing here reads epubveri-plugins any more: its plugin folders
# are the old copies and must not stand in for what users run.
SIGIL_PLUGINS="${SIGIL_PLUGINS_DIR:-$ROOT/../sigil-plugins}"
CALIBRE_PLUGINS="${CALIBRE_PLUGINS_DIR:-$ROOT/../calibre-plugins}"
CALIBRE_DEBUG="${CALIBRE_DEBUG:-/Applications/calibre.app/Contents/MacOS/calibre-debug}"
SIGIL_APP="${SIGIL_APP:-/Applications/Sigil.app/Contents}"
BIN="$(jq -r .target_directory <<< "$META")/release/epubveri"

# suite <label> <runner...> - a unittest suite must say OK, with no skips.
suite() {
  local label="$1"; shift
  local out
  out=$(EPUBVERI_BINARY="$BIN" "$@" 2>&1)
  local rc=$?
  local ran
  ran=$(grep -E '^Ran [0-9]+ tests' <<< "$out" | tail -1)
  if [ "$rc" -ne 0 ] || ! grep -qE '^OK$' <<< "$out"; then
    bad "$label: ${ran:-no test count}, not OK"
    grep -E '^(FAIL|ERROR):|Error:|^OK \(' <<< "$out" | head -10 | sed 's/^/        /'
    [ -z "$ran" ] && printf '%s\n' "$out" | tail -8 | sed 's/^/        /'
  else
    ok "$label: ${ran#Ran }, none skipped"
  fi
}

if [ ! -d "$SIGIL_PLUGINS" ] && [ ! -d "$CALIBRE_PLUGINS" ]; then
  bad "neither sigil-plugins nor calibre-plugins found - the plugin gate did not run"
else
  cargo build --release --bin epubveri >/dev/null 2>&1
  if [ ! -x "$BIN" ]; then
    bad "no release binary at $BIN to hand the plugins"
  else
    # What the three plugins show, per shelf book, published vs this build;
    # each change must be declared for this version (scripts/plugin-ab.py).
    if [ -z "$SHELF_COPY" ]; then
      bad "plugin A/B: no shelf copy to run on"
    elif [ -z "${PREV_BIN:-}" ] || [ ! -x "${PREV_BIN:-}" ]; then
      bad "plugin A/B: no published binary (the speed step fetches it)"
    else
      check "plugin A/B: every change the plugins would show is declared for $VERSION" \
        python3 -I "$ROOT/scripts/plugin-ab.py" --local "$BIN" --old "$PREV_BIN" \
          --version "$VERSION" --shelf "$SHELF_COPY"
    fi
    if [ -d "$SIGIL_PLUGINS/epubveri/tests" ]; then
      suite "Sigil plugin suite (sigil-plugins)" python3 "$SIGIL_PLUGINS/epubveri/tests/test_plugin.py"
      # The same plugin through Sigil's own launcher.py: the result XML Sigil
      # parses, container-relative bookpaths, absolute charoffsets. The suite
      # above calls plugin.run() on a container of its own making and cannot see
      # any of these. It skips without Sigil, which `suite` reads as a failure,
      # so a missing Sigil is said here instead (suggested at 0.27.0, added
      # 2026-10-14).
      if [ -d "$SIGIL_APP" ]; then
        SIGIL_APP="$SIGIL_APP" suite "Sigil in-app suite (launcher.py)" \
          python3 "$SIGIL_PLUGINS/epubveri/tests/test_in_sigil.py"
      else
        skip "Sigil not installed ($SIGIL_APP) - the in-app Sigil suite did not run"
      fi
    else
      bad "sigil-plugins not found ($SIGIL_PLUGINS) - the Sigil suites did not run"
    fi
    if [ ! -d "$CALIBRE_PLUGINS/epubveri/tests" ]; then
      bad "calibre-plugins not found ($CALIBRE_PLUGINS) - the calibre suites did not run"
    elif [ -x "$CALIBRE_DEBUG" ]; then
      suite "calibre editor plugin suite (calibre-plugins)" \
        "$CALIBRE_DEBUG" "$CALIBRE_PLUGINS/epubveri/tests/test_plugin.py"
      suite "calibre library plugin suite (calibre-plugins)" \
        "$CALIBRE_DEBUG" "$CALIBRE_PLUGINS/epubveri-library/tests/test_plugin.py"
    else
      skip "calibre not installed ($CALIBRE_DEBUG) - two of the three plugin suites did not run"
    fi
  fi
fi

# ------------------------------------------------------------------ verdict --
printf '\n\033[1m%s\033[0m\n' "Verdict"
echo "  $PASS passed, $FAIL failed, in $((SECONDS / 60)) min $((SECONDS % 60)) s"
if [ "$FAIL" -gt 0 ]; then
  printf '\033[31m  NOT READY\033[0m — fix these, then run again:\n'
  for f in "${FAILED[@]}"; do echo "    - $f"; done
  exit 1
fi
printf '\033[32m  READY\033[0m — git push origin main v%s\n' "$VERSION"
