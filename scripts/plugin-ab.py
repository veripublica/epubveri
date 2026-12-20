#!/usr/bin/env python3
"""What the editor plugins show their users, before and after a release.

All three plugins (sigil-plugins' `epubveri`, calibre-plugins' `epubveri` and
`epubveri-library`) fetch epubveri from `releases/latest`, so a release changes
what every installed copy shows, at once and without a plugin release. This
script is the release gate for that. It loads each plugin's own `client`
package from its repository, so it reads the envelope with the code users
run. It replaces epubveri-plugins' `verify-release.py`, which still loaded the
copies left there when the plugins moved out in November 2026.

Two modes:

  --local NEW --old OLD --shelf DIR   before the tag. Runs both binaries on
      every book under DIR, once each, with the plugins' own command line, and
      hands the same output to each plugin's `parse_envelope`. What a plugin
      shows is compared per book: verdict, status, the per-severity counts, and
      the (code, severity, advisory) findings. Every difference must be
      declared in the expected-differences file for this version, and every
      line declared there must happen. Anything else fails.

  --published --shelf DIR             after the tag. Drives each plugin's own
      downloader at releases/latest (asset name, SHA256SUMS listing, checksum,
      extraction) and runs one book through it.

The expected file (scripts/plugin-ab-expected.txt) names books by the first 16
hex digits of their SHA-256, never by title: the shelf is private. One line per
change: `<version> <sha16> <change>`, where `<change>` is `+CODE severity`,
`-CODE severity` (add ` advisory` for an advisory finding), `verdict OLD->NEW`
or `status OLD->NEW`. Lines for other versions are ignored. `#` starts a
comment.

Exit 0 when nothing undeclared differs (or, --published, all three work).
"""

import argparse
import collections
import concurrent.futures
import hashlib
import importlib.util
import os
import subprocess
import sys
import tempfile
import types

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
PROJECTS = os.path.dirname(ROOT)
PLUGINS = (
    ("sigil", os.path.join(PROJECTS, "sigil-plugins", "epubveri")),
    ("calibre", os.path.join(PROJECTS, "calibre-plugins", "epubveri")),
    ("calibre-library", os.path.join(PROJECTS, "calibre-plugins", "epubveri-library")),
)
EXPECTED = os.path.join(HERE, "plugin-ab-expected.txt")
RED, GREEN, OFF = "\033[31m", "\033[32m", "\033[0m"


def load(label, plugin_dir):
    """Import one plugin's `client` package (envelope, runner, binary) by path."""
    base = os.path.join(plugin_dir, "client")
    if not os.path.isfile(os.path.join(base, "envelope.py")):
        sys.exit("%s: no client package at %s" % (label, base))
    pkg = "ab_" + label.replace("-", "_")
    mod = types.ModuleType(pkg)
    mod.__path__ = [base]
    sys.modules[pkg] = mod
    out = {}
    for name in ("envelope", "runner", "binary"):
        spec = importlib.util.spec_from_file_location(
            "%s.%s" % (pkg, name), os.path.join(base, name + ".py"))
        m = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = m
        spec.loader.exec_module(m)
        out[name] = m
    return out


def books_under(shelf):
    found = []
    for d, _, files in os.walk(shelf):
        found += [os.path.join(d, f) for f in files if f.endswith(".epub")]
    if not found:
        sys.exit("no books under %s" % shelf)
    return sorted(found)


def sha16(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def run(binary, book):
    """The plugins' own command line (runner.run_epubveri, advisory on)."""
    p = subprocess.run([binary, "--format", "json", "-u", "-i", book, "--advisory"],
                       capture_output=True, timeout=300)
    return p.stdout, p.stderr, p.returncode


def view(envelope_mod, raw):
    env = envelope_mod.parse_envelope(*raw)
    findings = collections.Counter(
        (f.code, f.severity, bool(getattr(f, "advisory_basis", None))) for f in env.findings)
    counts = tuple(env.count(s) for s in ("fatal", "error", "warning", "info", "usage"))
    verdict = "valid" if env.is_valid else "invalid"
    return env.input_status, verdict, counts, findings


def changes(before, after):
    """The change tokens that explain before -> after, plus any field left over."""
    out = []
    if before[0] != after[0]:
        out.append("status %s->%s" % (before[0], after[0]))
    if before[1] != after[1]:
        out.append("verdict %s->%s" % (before[1], after[1]))
    fb, fa = before[3], after[3]
    for key in sorted(set(fb) | set(fa)):
        n = fa[key] - fb[key]
        if n:
            code, sev, adv = key
            tok = "%s%s %s%s" % ("+" if n > 0 else "-", code, sev, " advisory" if adv else "")
            out += [tok] * abs(n)
    # The counts follow from the findings; a count that moved on its own is a
    # change in the envelope's summary, and is never declarable.
    expect = tuple(before[2][i] + sum(
        (fa[k] - fb[k]) for k in set(fb) | set(fa) if k[1] == s)
        for i, s in enumerate(("fatal", "error", "warning", "info", "usage")))
    if expect != after[2]:
        out.append("UNEXPLAINED counts %s->%s" % (before[2], after[2]))
    return sorted(out)


def read_expected(version):
    want = collections.defaultdict(list)
    if not os.path.exists(EXPECTED):
        return want
    with open(EXPECTED, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            parts = line.split(None, 2)
            if len(parts) != 3:
                sys.exit("%s:%d: want '<version> <sha16> <change>'" % (EXPECTED, n))
            if parts[0] == version:
                want[parts[1]].append(parts[2])
    return {k: sorted(v) for k, v in want.items()}


def mode_local(args, plugins):
    if not args.old or not args.version:
        sys.exit("--local needs --old and --version")
    books = books_under(args.shelf)
    jobs = max(1, (os.cpu_count() or 4) - 2)
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        old = dict(zip(books, pool.map(lambda b: run(args.old, b), books)))
        new = dict(zip(books, pool.map(lambda b: run(args.local, b), books)))
        hashes = dict(zip(books, pool.map(sha16, books)))
    # Proof that both sides ran: every book gave an envelope on each side.
    empty = [b for b in books if not old[b][0] or not new[b][0]]
    if empty:
        print("%s  FAIL no envelope from one side for %d book(s), e.g. %s%s"
              % (RED, len(empty), os.path.basename(empty[0]), OFF))
        return 1
    want = read_expected(args.version)
    seen = {}
    bad = 0
    for label, mods in plugins:
        unexpected = []
        for b in books:
            got = changes(view(mods["envelope"], old[b]), view(mods["envelope"], new[b]))
            if got:
                seen[hashes[b]] = got
            if got != want.get(hashes[b], []):
                unexpected.append((b, got, want.get(hashes[b], [])))
        if unexpected:
            bad += 1
            print("%s  FAIL %-16s %d of %d books differ from what is declared%s"
                  % (RED, label, len(unexpected), len(books), OFF))
            for b, got, declared in unexpected:
                print("       book: %s" % os.path.basename(b))
                for tok in got:
                    if tok not in declared:
                        print("         %s %s %s" % (args.version, hashes[b], tok))
                for tok in declared:
                    if tok not in got:
                        print("         declared, did not happen: %s" % tok)
        else:
            n = sum(1 for b in books if want.get(hashes[b]))
            print("%s  ok   %-16s %d books, %d with the declared changes only%s"
                  % (GREEN, label, len(books), n, OFF))
    stale = sorted(set(want) - {hashes[b] for b in books})
    for h in stale:
        bad += 1
        print("%s  FAIL declared for a book not on this shelf: %s%s" % (RED, h, OFF))
    return bad


def mode_published(args, plugins):
    book = books_under(args.shelf)[0]
    bad = 0
    for label, mods in plugins:
        b, r = mods["binary"], mods["runner"]
        try:
            name = b.asset_name()
            sums = b.latest_checksums()
            if not sums.get(name):
                raise AssertionError("%s lists %d assets and none is %s"
                                     % (b.CHECKSUMS_NAME, len(sums), name))
            with tempfile.TemporaryDirectory() as tmp:
                path, _, _ = b.download_binary(tmp)
                env = r.run_epubveri(path, book, advisory=True)
            print("%s  ok   %-16s %s | %d assets listed | ran a book: %s, %d findings | %s%s"
                  % (GREEN, label, name, len(sums), env.input_status, len(env.findings),
                     env.tool_version, OFF))
        except Exception as exc:  # noqa: BLE001 - reported, and counted
            bad += 1
            print("%s  FAIL %-16s %s: %s%s" % (RED, label, type(exc).__name__, exc, OFF))
    return bad


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--local", metavar="NEW", help="this build")
    g.add_argument("--published", action="store_true")
    ap.add_argument("--old", metavar="OLD", help="the published binary (--local)")
    ap.add_argument("--version", help="the version being released (--local)")
    ap.add_argument("--shelf", required=True, help="a copy of the shelf")
    args = ap.parse_args()
    plugins = [(label, load(label, d)) for label, d in PLUGINS]
    bad = mode_local(args, plugins) if args.local else mode_published(args, plugins)
    if bad:
        print("\n%sNOT READY%s" % (RED, OFF))
        return 1
    print("\n%sall three plugins: %s%s" % (
        GREEN, "no undeclared change" if args.local else "the published release works", OFF))
    return 0


if __name__ == "__main__":
    sys.exit(main())
