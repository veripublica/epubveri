# Licensing, in plain terms

`epubveri` is licensed under **AGPL-3.0-only** ([`LICENSE`](./LICENSE)). Until
version 0.55.0 it was also offered under a commercial licence; that offer has
ended, and there is no other licence to ask for.

This page answers the questions people actually ask before adopting it. It is
short on purpose. **The full answers — including the GPL-compatibility
reasoning, clause by clause — live in one shared FAQ covering both `epubveri`
and its sibling `epubsana`:**

**→ [Licensing FAQ](https://github.com/veripublica/epubsana/blob/main/LICENSING-FAQ.md)**

There is deliberately only one canonical text, so the two projects cannot drift
into saying different things. This page does not repeat its legal reasoning; it
states the few things that are specific to `epubveri`, plus the commitment
behind all of it.

---

## Are the books I check covered by your license?

**No. Unconditionally.**

For `epubveri` the question does not even arise, and this is the one answer
that is simpler here than for any repair tool: **`epubveri` never writes to
your book.** It opens an EPUB, reads it, and reports what it found. There is no
code path by which any part of `epubveri` can end up inside an EPUB.

Your books are yours. Sell them, ship them to a retailer, give them away — the
license governs this software, not the data it reads.

## I check books commercially. Do I need permission?

**No.** Running `epubveri` — on your own books, on customers' books, inside
your company, as often as you like, for money — needs no permission. There is
no hobbyist/commercial distinction in how you may *use* it.

## When does the AGPL ask something of me?

In two cases, both about **distributing or serving this code** rather than
using it:

1. **You distribute a product that contains `epubveri`** — an e-reader, an
   editor, a retailer's ingestion pipeline. Its source has to be available
   under the AGPL.
2. **You run a modified version as a network service.** Its users have to be
   able to get your modified source.

If you are not doing one of those two things, the AGPL asks nothing of you.

## Can a Sigil or calibre plugin use `epubveri`? Can GPL-3.0 software?

Yes to both — but the reasoning is a licence-compatibility argument, and it
belongs in exactly one place rather than two.
**See the [Licensing FAQ](https://github.com/veripublica/epubsana/blob/main/LICENSING-FAQ.md)**,
which walks through GPLv3 §13 and AGPLv3 §13 and quotes both.

## Contributing

Contributions are welcome under AGPL-3.0-only; see
[`CONTRIBUTING.md`](./CONTRIBUTING.md). You keep the copyright in your work.

---

## The commitment, and the disclaimer

I am not a lawyer, and nothing here is legal advice. Where this page and
[`LICENSE`](./LICENSE) could be read differently, **`LICENSE` governs.**

What is *not* hedged is the commitment itself, which I can make plainly as the
copyright holder: **I will not come after users, plugin authors, or editor
projects.** The AGPL is here because work of mine was once closed and
commercialised by someone else and I got nothing back. It is aimed at that, and
at nothing that a person checking their own books is doing.

Questions: baris@kayadelen.com
