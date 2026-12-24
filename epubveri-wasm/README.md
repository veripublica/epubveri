# epubveri-wasm

WebAssembly bindings for [**epubveri**](https://github.com/veripublica/epubveri) — a
pure-Rust EPUB validator. Validate an `.epub` **entirely in the browser** (or any JS
runtime): no JVM, no server round-trip, no native dependencies. The bytes never leave
the page.

This is the WASM delivery of epubveri, a small/fast/embeddable alternative to the
official Java **epubcheck**. It reuses epubcheck-compatible message IDs (`RSC-…`,
`OPF-…`, `HTM-…`, …) so existing toolchains recognize the output.

## Install

```
npm install @veripublica/epubveri-wasm
```

## Usage (bundlers — webpack / Vite / Rollup)

The published package is built for **bundlers**, so there's no manual init step —
your bundler loads the `.wasm` for you:

```js
import { validate, version } from "@veripublica/epubveri-wasm";

const bytes = new Uint8Array(await file.arrayBuffer()); // a File / fetched .epub
const report = validate(bytes, undefined); // second arg: profile or undefined

console.log(report.status, report.summary); // "ok" | "problems", { error, warning, … }
for (const it of report.items) {
  console.log(`${it.severity} ${it.code}: ${it.message}`, it.location ?? "");
}
```

`report` is the veripublica machine envelope's `inputs[i]` shape — the *same*
object the CLI's `--format json` emits per input (minus `path`), so one parser
reads CLI, CI and browser output alike.

Using it **directly in a browser without a bundler**? Build the `web` target
instead (`wasm-pack build . --target web`), which exposes an async `init()` you
`await` once before calling `validate()` — that's what the demo below uses.

### Return shape (fully typed — real `.d.ts` ships in the package)

```ts
interface Report {
  status: string;        // "ok" (valid) | "problems" (error/fatal findings remain)
  summary: { fatal: number; error: number; warning: number; info: number; usage: number };
  items: Item[];
}
interface Item {
  type: string;          // "finding"
  code: string;          // epubcheck-compatible, e.g. "RSC-005"
  rule?: string;         // epubveri's finer sub-code, when present
  severity: string;      // "fatal" | "error" | "warning" | "info" | "usage"
  location?: string;     // container-relative path, when available
  position?: { line: number; column: number };
  message: string;       // epubveri's own message wording
  data?: {
    params: string[];            // the values interpolated into `message`
    element_path?: string;       // XPath-style path to the offending node
    namespaces: Map<string, string>;  // bindings that resolve element_path — a Map, see below
    advisory_basis?: string;     // "spec-silent", on ADV-* only
    violation_kind?: string;     // which of six kinds a schema violation is
    xml_error?: string;          // which way a document is not well-formed XML
  };
}

function validate(
  bytes: Uint8Array,
  profile?: string | null,
  advisory?: boolean | null,
  epubVersion?: string | null,
): Report;
function check_accessibility(bytes: Uint8Array, epubVersion?: string | null): Accessibility;
function version(): string;
```

### Accessibility

`check_accessibility()` is the CLI's `--accessibility`: what the book lacks by EPUB
Accessibility 1.1 and WCAG 2.1. It is a call of its own because none of it is an EPUB error;
`validate()` never returns any of it. `findings` holds the problems (`code`, `rule`, `level`,
`clause`, `location`, `position`, `message`, `data`), `manual` the questions a person still has
to answer (translate them by `key`), and `not_checked` the files that could not be read. **An
empty `findings` does not mean the book is accessible**, so do not show it as a pass.

### Profiles

`profile` mirrors epubcheck's `--profile` flag: pass `"dict"`, `"edupub"`, `"idx"`,
`"preview"`, or `undefined`/`null` for default behavior. Unknown names are treated as
`undefined` (permissive).

### Advisory checks

`advisory` mirrors the CLI `--advisory` flag: pass `true` to also emit the opt-in findings
no specification requires, at `usage` severity:

- **`ADV-*`** — no specification requires it, but the book is still probably wrong
  (unknown CSS property and descriptor names, a type selector naming no known element, an
  EPUB 2 package written in EPUB 3, two navigation entries landing on one document, an
  EPUB 2 manifest resource nothing draws, applies or loads, a `dc:date` epubcheck accepts
  that is not in the W3C date format the specifications name, a class selector such as
  `.-` whose name is not a CSS identifier, a cover `meta` whose content is not the id of any
  manifest item, an unquoted `url()` that CSS reads as malformed and browsers
  never load, a selector such as `#1a` or `p::before span` whose shape CSS rejects, so
  browsers drop the rule, and CSS a browser drops that epubcheck accepts: a pseudo-class
  such as `:hovr`, an at-rule such as `@medai`, an `@import` or `@namespace` after rules it
  must precede, a media feature such as `min-widht`, an `!important` inside a keyframe, a
  value its property cannot take such as `font-style: bold`, a reference that names its
  file only once it is percent-decoded, such as `Agatha%27nin.xhtml` for `Agatha'nin.xhtml`,
  and a content document with a media overlay but no CSS for the class names the package
  declares, where EPUB 3.3's "must" is lowercase).

It is **off by default**: leaving the argument out, or passing `false`/`undefined`,
produces a byte-identical report, so existing two-argument callers are unaffected. It never
affects `status`.

The verdict follows the specification, not epubcheck, so in a few listed cases a book that
passes epubcheck does not pass epubveri (a compressed `mimetype`, for one). The list, with
each clause, is in
[AGENTS.md](https://github.com/veripublica/epubveri/blob/main/AGENTS.md#known-differences-from-epubcheck).

### Forcing a version

`epubVersion` mirrors the CLI `-v` flag — pass `"2"`, `"2.0"`, `"3"` or `"3.0"` to validate
against that version whatever the book declares, or `undefined`/`null` to judge it as what
it declares. On a disagreement `PKG-001` reports it and the **requested** version wins, so
forcing a 3.0 book to 2.0 produces a long report. That is epubcheck's own behaviour, so a
ported invocation means the same thing in both tools. Unrecognized values behave like
`undefined`, as an unknown `profile` name does.

### Two differences from the CLI

**`PKG-016` is not reported here.** That check is about the `.epub` **file extension**
being lowercase, and this entry point only ever sees bytes, never a filename.

**`data.namespaces` is a `Map`, not a plain object.** That is how a Rust map crosses
into JavaScript here, and it is the one place this binding's shape differs from the
CLI's JSON, where the same field is an object. Use `data.namespaces.get("opf")`;
`data.namespaces["opf"]` is silently `undefined`. Everything else in `data` — added in
0.10.0, having previously been CLI-only — is exactly the CLI's shape.

**Nothing is filtered here.** The CLI hides `usage`-severity findings from its human
report unless you pass `-u`; this binding is a machine interface and always returns
every finding, exactly like `--format json`. Filter on `severity` yourself if your UI
wants the CLI's default view.

## Try the demo

The `demo/` folder has a zero-dependency drag-and-drop page. From the crate root:

```
wasm-pack build . --target web --out-name epubveri   # produces pkg/
# then serve this folder over HTTP (wasm needs http://, not file://):
#   any static server works, e.g. `miniserve .` or `python3 -m http.server`
# open http://localhost:8000/demo/
```

## Building from source

```
cargo install wasm-pack

# the published npm package (bundler target, @veripublica scope):
wasm-pack build . --target bundler --scope veripublica --out-name epubveri

# or the web target used by the demo above:
wasm-pack build . --target web --out-name epubveri
```

The generated package lands in `pkg/` (git-ignored). Each `--target`
(`bundler` / `web` / `nodejs`) emits different JS glue, so pick the one that
matches how you'll load it; use `--target nodejs` for Node.

## License

Licensed under **AGPL-3.0-only**. The npm package carries `LICENSE` (the AGPL)
and `LICENSE-THIRD-PARTY.txt`, the licences of the crates compiled into it.

> `LICENSE` here is a copy of the repository root's: `wasm-pack` only picks up
> licences from the crate directory. It also writes `package.json` before it
> copies them, so npm would not pack `LICENSE-THIRD-PARTY.txt`.
> `scripts/publish-wasm.sh` and the release workflow add it to `files`, and the
> workflow then checks the packed list.
