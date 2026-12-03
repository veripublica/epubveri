#!/usr/bin/env bash
#
# Publish the epubveri-wasm npm package (@veripublica/epubveri-wasm),
# robustly against iCloud "file 2" conflict copies.
#
# MANUAL FALLBACK. The normal route is a `v*` tag, which publishes via
# .github/workflows/publish-npm.yml on a runner - no 2FA prompt, no iCloud,
# no `.dirty` version, and a provenance attestation. Reach for this script
# when that path is unavailable (npm's trusted-publishing link broken, GitHub
# Actions down) or to inspect a build locally with the no-argument dry-run.
#
# The project directory can live under an iCloud-synced path (e.g.
# ~/Documents). iCloud then periodically drops sync-conflict copies
# ("LICENSE 2", "README 2.md", …) into the gitignored epubveri-wasm/pkg/
# build directory. On 0.7.2 two such copies slipped into the published
# npm tarball. To avoid it, this script builds in place, then stages a
# clean copy OUTSIDE the iCloud tree (in $TMPDIR) and publishes from there,
# so iCloud can't inject conflict copies between build and publish.
#
# Usage:
#   scripts/publish-wasm.sh              # build + dry-run only
#   scripts/publish-wasm.sh <otp>        # build + real publish (2FA code)
#
# The version comes from epubveri-wasm/Cargo.toml — bump it (and keep it in
# sync with the crate) before running.

set -euo pipefail
cd "$(dirname "$0")/.."

# A real publish requires a clean working tree. build.rs bakes
# `+<short-hash>[.dirty]` into the version that `version()` reports — the whole
# point being that a build says exactly which source it came from — and it
# derives `.dirty` from `git status --porcelain`, which also counts *untracked*
# files. So a stray uncommitted file, even one unrelated to the crate, ships a
# release package that reports itself as `0.7.6+45ae97a.dirty`. That is how
# 0.7.6 went out (an uncommitted CI workflow was sitting in the tree), and npm
# will not let a version be republished, so this has to be caught beforehand.
#
# Only the real publish is gated: a dirty tree during development is normal,
# and the no-argument dry-run stays usable there — it just warns.
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then
  if [ -n "${1:-}" ]; then
    echo "!! Working tree is not clean — refusing to publish." >&2
    echo "   The build would bake a '.dirty' suffix into the published" >&2
    echo "   version string, and npm cannot republish a version." >&2
    echo "   Commit or stash the following, then re-run:" >&2
    git status --short >&2
    exit 1
  fi
  echo "!! Working tree is not clean; this build will be marked '.dirty'."
  echo "   Fine for a dry-run — commit before publishing for real."
fi

echo "==> Building epubveri-wasm (bundler, @veripublica scope)"
rm -rf epubveri-wasm/pkg
wasm-pack build epubveri-wasm --target bundler --scope veripublica --out-name epubveri

# wasm-pack writes `files` before it copies the licences, so npm would drop these.
# `LICENSE` needs no entry: npm always packs it.
jq '.files += ["LICENSE-COMMERCIAL.md", "LICENSE-THIRD-PARTY.txt"]' epubveri-wasm/pkg/package.json > epubveri-wasm/pkg/package.json.new
mv epubveri-wasm/pkg/package.json.new epubveri-wasm/pkg/package.json

STAGE="${TMPDIR:-/tmp}/epubveri-wasm-pkg"
rm -rf "$STAGE"
cp -R epubveri-wasm/pkg "$STAGE"

# Belt-and-suspenders: drop any iCloud conflict copies that were present at
# copy time ("LICENSE 2", "LICENSE-COMMERCIAL 2.md", …). /tmp itself is not
# iCloud-synced, so none are created after this point.
find "$STAGE" \( -name '* [0-9]' -o -name '* [0-9].*' \) -delete
if find "$STAGE" \( -name '* [0-9]' -o -name '* [0-9].*' \) | grep -q .; then
  echo "!! conflict copies still present in $STAGE — aborting" >&2
  exit 1
fi

echo "==> Staged package ($(find "$STAGE" -type f | wc -l | tr -d ' ') files):"
ls "$STAGE"

# Fail fast if this version is already on npm. The package.json version comes
# from epubveri-wasm/Cargo.toml at build time, so the usual cause is forgetting
# to bump it - publishing a stale pkg/ then fails deep inside npm with the
# opaque "You cannot publish over the previously published versions" error.
# Catch it here with an actionable message instead (2026-07-24, after that bit
# during the 0.7.3 release).
PKG_NAME=$(node -p "require('$STAGE/package.json').name")
PKG_VER=$(node -p "require('$STAGE/package.json').version")
echo "==> Version check: $PKG_NAME@$PKG_VER"
if npm view "$PKG_NAME@$PKG_VER" version >/dev/null 2>&1; then
  echo "!! $PKG_NAME@$PKG_VER is already published on npm." >&2
  echo "   Bump 'version' in epubveri-wasm/Cargo.toml (keep it in sync with the" >&2
  echo "   epubveri crate), then re-run this script." >&2
  exit 1
fi

echo "==> npm publish --dry-run"
npm publish "$STAGE" --dry-run --access public

if [ -n "${1:-}" ]; then
  echo "==> npm publish (real, with OTP)"
  npm publish "$STAGE" --access public --otp="$1"
  echo "==> Published. Verify: npm view @veripublica/epubveri-wasm version"
else
  echo
  echo "Dry-run only. To publish for real, re-run with your 2FA code:"
  echo "    scripts/publish-wasm.sh <otp>"
fi
