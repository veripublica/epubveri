#!/usr/bin/env bash
#
# Step 6 of a release: verify from the artefacts, not the workflows. Read-only:
# it downloads into a temporary directory and changes nothing anywhere.
# Copied from epubsana's (RELEASING.md §1), with epubveri's two extra checks:
# `releases/latest` (a failed attach job leaves the tag but no release, and the
# plugins fetch `latest`), and the plugins' own check of the published binary.
#
# Usage: scripts/release-verify.sh 0.52.0
#
# Prints one line per item (ok / FAIL) and a verdict; exit 0 only if all pass.
# npm lags its own publish by minutes (every release so far), so the npm
# tarball is polled for up to 10 minutes before it counts as missing.

set -uo pipefail
cd "$(dirname "$0")/.."

V="${1:?usage: scripts/release-verify.sh X.Y.Z}"
REPO=veripublica/epubveri
PLUGINS="${PLUGINS:-../epubveri-plugins}"
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
PASS=0; FAIL=0
ok()  { echo "  ok    $1"; PASS=$((PASS + 1)); }
bad() { echo "  FAIL  $1"; FAIL=$((FAIL + 1)); }

# The local-only docs (.gitignore and .git/info/exclude); none may ship.
LOCAL_ONLY='(CLAUDE\.md|docs/(DECISIONS|INSTRUMENTS|SESSION_LOG|PROGRESS_LOG|UPSTREAM_TRIAGE|OUTREACH)\.md)'

# ------------------------------------------------------------------ crates.io
if curl -sfL -A "epubveri-release (github.com/veripublica/epubveri)" \
     -o "$W/c.crate" "https://static.crates.io/crates/epubveri/epubveri-$V.crate"; then
  ok "crates.io serves epubveri $V"
  LEAK=$(tar tzf "$W/c.crate" | grep -E "^epubveri-$V/$LOCAL_ONLY$" || true)
  [ -z "$LEAK" ] && ok "crate has no local-only doc" || bad "crate ships: $LEAK"
else
  bad "crates.io does not serve epubveri $V"
fi

# ------------------------------------------------------------------ npm
TGZ="https://registry.npmjs.org/@veripublica/epubveri-wasm/-/epubveri-wasm-$V.tgz"
for _ in $(seq 1 "${NPM_POLLS:-40}"); do curl -sfL -o "$W/n.tgz" "$TGZ" && break; sleep 15; done
if [ -s "$W/n.tgz" ]; then
  ok "npm serves @veripublica/epubveri-wasm $V"
  L=$(tar tzf "$W/n.tgz")
  for f in package/LICENSE package/LICENSE.COMMERCIAL.md package/LICENSE-THIRD-PARTY.txt package/epubveri.d.ts; do
    grep -qx "$f" <<< "$L" && ok "npm tarball has ${f#package/}" || bad "npm tarball lacks ${f#package/}"
  done
  LEAK=$(grep -E "^package/$LOCAL_ONLY$" <<< "$L" || true)
  [ -z "$LEAK" ] && ok "npm tarball has no local-only doc" || bad "npm tarball ships: $LEAK"
  # The tarball can be served before the dist-tag moves.
  LATEST=$(curl -sf "https://registry.npmjs.org/@veripublica/epubveri-wasm" | jq -r '."dist-tags".latest')
  [ "$LATEST" = "$V" ] && ok "npm latest is $V" || bad "npm latest is $LATEST, not $V"
else
  bad "npm tarball not served after $(( ${NPM_POLLS:-40} * 15 ))s: $TGZ"
fi

# ------------------------------------------------------------------ GitHub release
# `latest`, not the tag: the attach job is gated, so a failed run leaves the
# tag pointing at nothing the plugins can fetch.
LATEST_TAG=$(gh release view --repo "$REPO" --json tagName -q .tagName 2>/dev/null || echo none)
[ "$LATEST_TAG" = "v$V" ] && ok "releases/latest is v$V" || bad "releases/latest is $LATEST_TAG, not v$V"

N=$(gh release view "v$V" --repo "$REPO" --json assets -q '.assets | length' 2>/dev/null || echo 0)
[ "$N" = 9 ] && ok "release v$V has 9 assets" || bad "release v$V has $N assets, not 9"

TRIPLE=$(rustc -vV | sed -n 's/^host: //p')
A="epubveri-$TRIPLE.tar.gz"
if gh release download "v$V" --repo "$REPO" -D "$W" -p SHA256SUMS.txt -p "$A" 2>/dev/null; then
  (cd "$W" && shasum -a 256 -c SHA256SUMS.txt --ignore-missing >/dev/null 2>&1) \
    && ok "$A matches SHA256SUMS.txt" || bad "$A does not match SHA256SUMS.txt"
  gh attestation verify "$W/$A" --repo "$REPO" >/dev/null 2>&1 \
    && ok "$A provenance attestation verifies" || bad "$A attestation does not verify"
  mkdir -p "$W/x" && tar xzf "$W/$A" -C "$W/x"
  BIN=$(find "$W/x" -type f -name epubveri | head -1)
  GOT=$("$BIN" --version 2>/dev/null || echo "no binary")
  if [[ "$GOT" == "epubveri $V+"* && "$GOT" != *dirty* ]]; then ok "binary reports '$GOT'"
  else bad "binary reports '$GOT' (want epubveri $V+<sha>, no .dirty)"; fi
else
  bad "could not download $A and SHA256SUMS.txt"
fi

# ------------------------------------------------------------------ plugins
# A release is a change to running plugin code: all three fetch `latest`.
if [ -f "$PLUGINS/scripts/verify-release.py" ]; then
  if OUT=$(python3 -I "$PLUGINS/scripts/verify-release.py" --published 2>&1); then
    ok "plugins: $(printf '%s\n' "$OUT" | tail -1 | sed $'s/\x1b\\[[0-9;]*m//g')"
  else
    bad "plugins: verify-release.py --published failed"
    printf '%s\n' "$OUT" | tail -15 | sed 's/^/        /'
  fi
else
  bad "plugins: $PLUGINS/scripts/verify-release.py not found — the plugin check did not run"
fi

echo
echo "$PASS ok, $FAIL failed"
[ "$FAIL" = 0 ] && echo "VERIFIED: epubveri $V" || { echo "NOT VERIFIED"; exit 1; }
