# Contributing

Contributions are welcome. `epubveri` is licensed under **AGPL-3.0-only**
([`LICENSE`](./LICENSE)), and so is everything contributed to it: by opening a
pull request you agree that your contribution is licensed under AGPL-3.0-only,
and you confirm that you have the right to license it that way. You keep the
copyright in your work. There is no contributor agreement to sign.

## The most useful contribution

A book that `epubveri` gets wrong. A wrong error on a valid book matters most,
then a fault it misses. Please [open an issue](https://github.com/veripublica/epubveri/issues)
with the smallest book that shows it, the output, and what you expected.

## Before a pull request

- For anything larger than a small fix, open an issue first, so we can agree on
  the approach before you spend time on it.
- **The specification decides the verdict, not epubcheck.** A new or changed
  finding cites the clause it rests on and must be true in every case it fires.
  Where the specification is silent, epubcheck's message id and verdict are the
  default.
- Write our own message wording. Message **ids** follow epubcheck's.
- Don't commit test books or epubcheck's fixtures. Tests build the files they
  need in code.
- `cargo fmt --check`, `cargo clippy --workspace --all-targets` and
  `cargo test --workspace` must pass.

Questions: baris@kayadelen.com
