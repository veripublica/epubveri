# Getting started with epubveri

A beginner-friendly guide to checking an EPUB file with **epubveri** — no
prior command-line experience assumed, and **no need to install Rust or
anything else** if you use one of the ready-made options below.

epubveri looks at an `.epub` file and tells you whether it's valid, and if
not, exactly what's wrong and where. It's a faster, install-free
alternative to the official `epubcheck`.

---

## Pick the easiest option for you

| You want to… | Use this | Install needed |
|---|---|---|
| Just check one book, right now | [In your browser](#option-1-in-your-browser-nothing-to-install) | None |
| Edit books in **Sigil** or **calibre** | [A plugin for your editor](#option-2-inside-sigil-or-calibre-a-plugin-does-it-for-you) | The plugin — it fetches the rest |
| Check books regularly on your computer | [A downloaded program](#option-3-download-the-ready-to-run-program) | None (just download) |
| Use it inside your own code | [INTEGRATING.md](INTEGRATING.md) and [AGENTS.md](../AGENTS.md) | Rust |

---

## Option 1: In your browser (nothing to install)

Open **<https://veripublica.github.io/epubveri/>** and drag your `.epub`
onto the page. It runs entirely on your own machine (the file is never
uploaded anywhere) and shows the same results as the program. This is the
quickest way to try it.

---

## Option 2: Inside Sigil or calibre (a plugin does it for you)

If you edit books in **[Sigil](https://sigil-ebook.com/)** or keep them in
**[calibre](https://calibre-ebook.com/)**, you do not need to download anything
from this guide. A plugin fetches the epubveri program for you, keeps it up to
date, and shows the findings inside the program you already use.

There are two sets of plugins, and they are not the same thing.

### Ours

Written and maintained by us, GPL-3, in two repositories, one per editor:
[**veripublica/sigil-plugins**](https://github.com/veripublica/sigil-plugins)
and [**veripublica/calibre-plugins**](https://github.com/veripublica/calibre-plugins).
Three of them run epubveri, each with its own version:

| Plugin | What it does | Install it from |
|---|---|---|
| Sigil | checks the book you are editing | the zip from the [sigil-plugins download table](https://github.com/veripublica/sigil-plugins#download), then Plugins → Manage Plugins → Add Plugin |
| calibre, Edit Book | checks the book you are editing | the zip from the [calibre-plugins table](https://github.com/veripublica/calibre-plugins#readme), then Preferences → Plugins → Load plugin from file |
| calibre, library | checks every EPUB in your library at once and shows which defects recur across it | the same table and the same steps |

Each repository's README has a table with the current version of every plugin
and a direct download; use it rather than the Releases page, whose "Latest"
label marks whichever plugin was released last. The same two repositories also
hold the plugins for [epubsana](https://github.com/veripublica/epubsana), which
repairs what epubveri finds, and
[kepubverto](https://github.com/veripublica/kepubverto), which makes a KEPUB
for Kobo readers. Releases from before the move (Sigil before 0.3.5, calibre
Edit Book before 0.4.6, calibre library before 0.5.4) are still in
[epubveri-plugins](https://github.com/veripublica/epubveri-plugins).

They verify the epubveri binary against the release's `SHA256SUMS.txt` before
running it, and again before every later run. **They show every finding by
default**, each line labelled, so a book gets the same report in the editor as
on the command line. In calibre you can turn the usage notes and the advisory
findings off in *Preferences → Plugins → epubveri → Customize*. Sigil gives a
plugin no settings screen, so the Sigil plugin keeps the same switches in a
file, `<Sigil preferences>/plugins_prefs/epubveri/epubveri.json`, which it
writes on its first run with everything on. Neither can hide an error or a
warning.

**They are young.** The Sigil one was first released on 2 September 2026 and
has been run on macOS, Windows and Linux. The calibre ones followed from 3
September. We develop and test those on macOS only: users have run them on other
platforms, Windows included, but we have not run them there ourselves.
Bugs go to the issue tracker of
[sigil-plugins](https://github.com/veripublica/sigil-plugins/issues) or
[calibre-plugins](https://github.com/veripublica/calibre-plugins/issues).

### Doitsu's

Written, unprompted and before ours, by the MobileRead member *Doitsu*; also
GPL-3. **They have been in people's hands longer than ours have**, and his
Sigil plugin is the one listed in Sigil's
[Plugin Index](https://www.mobileread.com/forums/showthread.php?t=247431).

| Editor | Plugin thread |
|---|---|
| Sigil | [\[Plugin\] epubveri](https://www.mobileread.com/forums/showthread.php?t=374939) |
| calibre (Edit Book) | [\[Editor Plugin\] epubveri](https://www.mobileread.com/forums/showthread.php?t=374940) |

**We do not maintain them and cannot fix them**, so questions and bug reports
belong in those threads. They **hide `usage`-severity and `--advisory`
messages until you switch them on** in the plugin's preferences, so a book can
look cleaner inside your editor than it does on the command line. Nothing is
broken when that happens.

### Which one

If you already have one that works, keep it. Ours is worth trying if you want
every finding without configuring anything, a check of your whole calibre
library, or the thing you are running to be maintained by the people who write
epubveri. Doitsu's is the safer bet where ours has had less use — which today
means calibre on Windows and Linux.

Everything below — picking an archive, getting past the first-run security
prompt, typing commands — is about running epubveri yourself. If a plugin
covers you, skip ahead to [Understanding the
results](#understanding-the-results), which applies either way.

---

## Option 3: Download the ready-to-run program

### Step 1 — Download the right file

Go to the **[latest release](https://github.com/veripublica/epubveri/releases/latest)**
and download the one archive that matches your computer:

| Your computer | File to download |
|---|---|
| **Mac** with Apple Silicon (M1/M2/M3/M4) | `epubveri-aarch64-apple-darwin.tar.gz` |
| **Mac** with an Intel chip (older Macs) | `epubveri-x86_64-apple-darwin.tar.gz` |
| **Windows** (almost all PCs) | `epubveri-x86_64-pc-windows-msvc.zip` |
| **Windows on ARM** (e.g. Surface Pro X, Snapdragon laptops) | `epubveri-aarch64-pc-windows-msvc.zip` |
| **Linux** (Intel/AMD — most PCs and servers) | `epubveri-x86_64-unknown-linux-musl.tar.gz` |
| **Linux on ARM** (Raspberry Pi, ARM servers) | `epubveri-aarch64-unknown-linux-musl.tar.gz` |

> **Ignore the two "Source code" entries at the bottom of that page.** GitHub
> adds them to every release automatically; they contain the program's source
> text, not the program, and nothing in them will run. The file you want is
> one of the eight named above, and its name starts with `epubveri-`.
>
> There is also a small `SHA256SUMS.txt`. You do not need it to run epubveri —
> it is there so anyone who wants to can check their download is intact and
> unaltered. `docs/INTEGRATING.md` explains how, and what it does and does not
> prove.

> **Not sure which Mac you have?** Click the Apple menu → **About This Mac**.
> If the chip says "Apple", pick Apple Silicon; if it says "Intel", pick
> Intel.
>
> **Not sure about Windows?** Pick the regular **Windows** file — nearly all
> PCs are that kind. Only choose *Windows on ARM* if you know your laptop
> uses an ARM/Snapdragon chip.
>
> **Which Linux file?** The ones listed above are **`musl` builds** — a
> single self-contained program with no dependencies that runs on any Linux
> distribution (including Alpine and older systems). If you specifically
> prefer a dynamically-linked build, a `…-linux-gnu.tar.gz` is also published
> for each architecture on the same release page; the `musl` one is the safe
> default.

### Step 2 — Unpack it

Double-click the downloaded archive to unpack it. Inside you'll find a
single program file named `epubveri` (or `epubveri.exe` on Windows). Put
it somewhere easy to find, such as your **Downloads** or **Desktop**
folder.

### Step 3 — Let it run the first time

Because this is a small independent project (not signed with a paid
Apple/Microsoft developer certificate), your system may warn you the first
time. This is expected — here's how to get past it:

- **macOS** — Opening it may say *"epubveri cannot be opened because Apple
  cannot check it for malicious software."* Either:
  - Open the **Terminal** app and run this once (adjust the path to where
    you put it), which clears the quarantine flag:
    ```sh
    xattr -d com.apple.quarantine ~/Downloads/epubveri
    ```
  - …or go to **System Settings → Privacy & Security**, scroll down, and
    click **Allow Anyway** next to the epubveri message, then try again.

- **Windows** — If you see *"Windows protected your PC"*, click **More
  info → Run anyway**. (You can also right-click the file → **Properties**
  → check **Unblock** → **OK**.)

- **Linux** — Mark it as executable once, in a terminal:
  ```sh
  chmod +x ~/Downloads/epubveri
  ```

### Step 4 — Run it

epubveri is a command-line tool, so you run it from a terminal:

- **macOS**: open the **Terminal** app (Applications → Utilities, or search
  "Terminal" in Spotlight).
- **Windows**: open **PowerShell** or **Command Prompt** (search for it in
  the Start menu).
- **Linux**: open your terminal.

Then type the program's location, ` -i ` (the book is always passed with
`-i`), and the book's location. The easiest way to avoid typing long paths is
to **drag the file into the terminal window** — it fills in the full path for
you:

```sh
# Type the program name (or drag the epubveri file in), then type " -i ",
# then drag your .epub file in, and press Enter:
~/Downloads/epubveri -i ~/Desktop/my-book.epub
```

On Windows it looks like this (from PowerShell):

```powershell
C:\Users\you\Downloads\epubveri.exe -i C:\Users\you\Desktop\my-book.epub
```

That's it. To see all options at any time, run `epubveri --help`.

---

## Understanding the results

A typical run looks like this:

```
ERROR RSC-005: EPUB 2 <spine> is missing the required 'toc' (NCX) attribute [OEBPS/content.opf:8:3]
— 1 error(s), 0 warning(s): INVALID
```

Reading a line from left to right:

- **`ERROR`** — how serious it is. See the table below.
- **`RSC-005`** — a short code identifying the kind of problem. These are
  the **same codes epubcheck uses**, so you can look any of them up in
  [epubcheck's message documentation](https://www.w3.org/publishing/epubcheck/docs/messages/)
  and existing tutorials still apply.
- **the message** — a plain-English description.
- **`[OEBPS/content.opf:8:3]`** — *where* it is: the file inside the EPUB,
  then the line and column. (A few kinds of check can't point at an exact
  line and show just the file name — that's normal.)

The last line is the summary and verdict: **VALID** or **INVALID**.

### Why is this an error?

Every line has a code, such as `RSC-007`. For the most common ones you can ask
why the rule exists and what usually repairs it:

```sh
epubveri --explain RSC-007
```

It quotes the sentence of the EPUB specification the rule comes from and gives
its link. Twenty-two rules are explained so far. For the others it says which ones
there are.

### How serious is it? The five levels

epubveri uses the same five levels epubcheck does. Two of them decide the
verdict; the rest are things worth knowing that do **not** fail your book.

| Level | Makes the book invalid? | Shown by default? | What it means |
|---|---|---|---|
| `FATAL` | **yes** | yes | Something stopped the check partway — a file that isn't valid XML, say. |
| `ERROR` | **yes** | yes | A real rule is broken. |
| `WARNING` | no | yes | Allowed, but very likely not what you meant. |
| `INFO` | no | yes | A neutral fact about the book. |
| `USAGE` | no | **no — use `-u`** | Names a feature the book *uses*. Nothing is wrong. |

**`USAGE` is hidden unless you ask for it, exactly as in epubcheck.** These
lines describe correct content — an `@font-face` declaration, a file in the
container that the manifest doesn't list — and reading them as problems is a
mistake the tool shouldn't invite. Ask for them with `-u` (or `--usage`) when
you want the full picture:

```sh
epubveri -u -i my-book.epub
```

### The two switches, and what is on by default

This is the part that trips people up, so here it is in one place. epubveri
has exactly two switches that change *which findings you see* — and **neither
changes the verdict**:

| | Default | What it adds |
|---|---|---|
| `-u`, `--usage` | **off** | The `USAGE` lines described above. |
| `--advisory` | **off** | `ADV-*` findings: no specification requires it, but the book is still probably wrong. |

`--advisory` findings never affect `VALID`/`INVALID` or the exit code, by
permanent design.

### What about accessibility?

`--accessibility` adds a second list under the report: what the book lacks for
accessibility, by EPUB Accessibility 1.1 and WCAG 2.1. The EPUB verdict does not
change, whatever that list says.

```
epubveri -i book.epub --accessibility
```

It finds only what a program can be sure of: missing accessibility metadata, an
image with no text alternative, a document with no title, text whose language is
not stated, page breaks the page list does not link. **An empty list does not mean the book is accessible.** Under it are
the questions a person has to answer for this book, such as whether each `alt`
says what its image is for.

### Why does it disagree with epubcheck?

**The verdict follows the specification, not epubcheck.** Almost always the two
agree. Where they do not, epubveri does what the specification says, in both
directions: it accepts what the specification allows even if epubcheck rejects
it, and it reports what the specification forbids even if epubcheck does not.
So a book can pass epubcheck and fail epubveri. Every such case is listed, with
its clause and the upstream issue, in
[AGENTS.md](../AGENTS.md#known-differences-from-epubcheck).

### The order the findings come in

By default the report is **grouped by severity, most serious first** — fatals,
then errors, then warnings, then info — because that is the order most people
work in: fix what makes the book invalid, run it again, then look at the rest.
Inside each group the findings stay in file order, so each group still reads
top-to-bottom.

If you would rather walk the book once, front to back, whatever the severities:

```sh
epubveri --sort document -i my-book.epub
```

Both orders contain exactly the same findings; only the arrangement differs, and
neither changes the verdict.

### The exit code (for scripting)

If you're calling epubveri from a script, it also returns a standard exit
code: **`0`** = valid, **`1`** = at least one error or fatal was found, **`2`**
= the tool couldn't run or couldn't read an input at all (a missing or
unreadable file). A file that *is* readable but broken — even one that isn't a
valid ZIP — still gets a verdict (a `FATAL` finding, exit `1`), not exit `2`.

With more than one `-i`, epubveri validates every book and reports on each; the
exit code is the worst across them.

---

## Handy options

**Just the codes** — for feeding into another tool or a script, print only
the list of message IDs:

```sh
epubveri --format ids -i my-book.epub
```

**Machine-readable output** — for a tool, a CI job, or another program, print
the shared JSON envelope (one object; the browser demo can save the same file):

```sh
epubveri --format json -i my-book.epub
```

> **Writing a plugin or a tool around epubveri?** Read
> **[INTEGRATING.md](INTEGRATING.md)** first. Short version: parse
> `--format json`, never the human output. The JSON is a documented, stable
> contract, while the human text is free to change wording, order and spacing
> between releases. Note that `-u` decides what the JSON contains too, so pass
> it if your tool wants everything — and filter in your own interface, or the
> summary you show will describe your flags rather than the book.

**A different order** — group by severity (the default) or walk the book in
file order:

```sh
epubveri --sort document -i my-book.epub
```

**Extension profiles** — if your book targets a specific EPUB extension,
you can additionally enforce its rules (same idea as epubcheck's
`--profile`). The available profiles are `dict` (Dictionaries &
Glossaries), `edupub` (EDUPUB), `idx` (Indexes), and `preview` (Previews):

```sh
epubveri --profile dict -i my-dictionary.epub
```

**Checking against a specific EPUB version** — normally epubveri judges a
book as whatever version its package document declares, which is almost
always what you want. If you need to ask "would this pass as EPUB 2?", say so
with `-v` (the same flag epubcheck uses):

```sh
epubveri -v 2.0 -i my-book.epub
```

On a disagreement you get a `PKG-001` warning and the version you asked for
wins — so checking an EPUB 3 book as 2.0 produces a long list of complaints
that are really all one complaint ("this isn't an EPUB 2 book"). Note that
`-v` takes a value and `-V` prints epubveri's own version; they are one
letter apart because epubcheck's flag is `-v`.

---

**Check a book you have unpacked** (a folder with `mimetype` and `META-INF` in
it), without packing it first:

```sh
epubveri -i my-book/
```

If the folder also holds files that are not part of the book, such as scripts or
a `node_modules` folder, leave them out:

```sh
epubveri -i my-book/ --ignore-undeclared-files
```

This skips every file the book's manifest does not list. If a page uses such a
file, that is still reported.

The folder must hold one book, not a collection. Check the finished `.epub` too
before you publish it: a few faults exist only in the packed file.

## Getting help or reporting a problem

- Run `epubveri --help` for the full list of options.
- If epubveri reports an error on a book you believe is valid (or misses
  one it should catch), please open an issue at
  <https://github.com/veripublica/epubveri/issues> — ideally with the
  message it printed and, if you can share it, the file. Reports like that
  are how the tool improves.

For developers who want to embed epubveri or build it from source, see the
[AGENTS.md](../AGENTS.md) and [ARCHITECTURE.md](./ARCHITECTURE.md).
