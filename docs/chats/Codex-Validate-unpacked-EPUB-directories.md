# Validate unpacked EPUB directories

> implement this feature request:
>
>
>
> [https://github.com/veripublica/epubveri/issues/156](https://github.com/veripublica/epubveri/issues/156)
>
>
> ````sql
> validate unpacked EPUB directories
>
> currently, validating unpacked EPUB directories fails with
>
> ```
> $ epubveri -i .
> error: . is a directory. epubveri validates the packaged .epub file; unpacked EPUB directories are not supported. Zip the directory first (mimetype first and stored), or pass the .epub file.
> ```
>
> use case:
> in my [epub-fxl-scanner](https://github.com/milahu/epub-fxl-scanner) i generate "unpacked EPUB files" which are tracked in git repos (with minimal diffs)
> and packed EPUB files are just optional build artifacts
>
> with epubcheck, this just works like
>
> ```sh
> epubcheck -mode exp . 2>&1 | grep -v '^ERROR(RSC-032)'
> ```
> ````

<details><summary>8 previous messages</summary>

> I’ll trace how the CLI and library open books, then add directory validation and test it against packaged EPUBs.
>
> <details><summary>Ran 9 commands</summary>
>
> - Ran `/run/current-system/sw/bin/bash -lc "rg -n 'directory|validate_path|validate_bytes_with_options' src/{lib,main,ocf}.rs; rg -n 'unpacked|is a directory|directory_input' tests docs README.md SECURITY.md; head -110 src/ocf.rs; git status --short"`
> - Ran `mkdir -p /tmp/nix-shell-2545294-36723681`
> - Ran `rg -n 'directory|validate_path|validate_bytes_with_options' src/{lib,main,ocf}.rs; rg -n 'unpacked|is a directory|directory_input' tests docs README.md SECURITY.md; head -90 src/ocf.rs; git status --short`
> - Ran `sed -n '248,275p;390,428p' src/lib.rs; sed -n '475,518p' src/main.rs; sed -n '1350,1750p' src/ocf.rs | grep -v '^ *//'; rg -n 'directory|packaged|other file' README.md SECURITY.md docs/INTEGRATING.md src/main.rs; cat Cargo.toml |grep -E 'zip|temp|rust-version'; cargo test --offline --no-run 2>&1 | head -8`
> - Ran `cargo test --no-run >/tmp/epbuild 2>&1`
> - Ran `rg -n 'archive|fn read\(|fn has\(' src/ocf.rs | head -23; rg 'directory|unpacked' -g '*.py' | head -25; head -35 SECURITY.md; rg 'EPUB file|\.epub' src/main.rs | head; tail /tmp/epbuild`
> - Ran `cargo test --locked --no-run >/tmp/epbuild2 2>&1`
> - Ran `sed -n '737,817p;858,937p' src/ocf.rs; rg 'archive\.' src -g '!ocf.rs' |head; tail /tmp/epbuild2; head -42 src/main.rs; rg 'directory|unpacked' -g '*.sh'|head; head -25 README.md; rg 'rustix|cap-std' Cargo.lock`
> - Ran `rg 'directory|unpacked|folder' docs/USAGE.md AGENTS.md |tail -14; sed -n '615,624p' src/ocf.rs; rg 'fn .*book|fn .*epub' src/lib.rs|head -18; head -25 CHANGELOG.md; rg 'inflate_index|\.archive' src/ocf.rs; tail /tmp/epbuild2; cat Cargo.toml|grep '^\['`
>
> </details>
>
> The validator already separates container reads from document checks. I’ll add a directory reader there so unpacked books use the same rules and size limits. I’ll skip ZIP-specific checks, validate `mimetype` when present, and ignore `.git` metadata.
>
> <details><summary>Explored 3 files, ran 7 commands</summary>
>
> - Ran `sed -i '/^\[profile.release\]/i [target.\x27cfg(not(target_arch = "wasm32"))\x27.dependencies]\ncap-std = "4"\n' Cargo.toml; tail /tmp/epbuild2; sed -n '215,235p' docs/INTEGRATING.md; rg 'fn epub3_minimal' src/lib.rs -A22`
>
> - Ran `cargo check >/tmp/epcheck 2>&1`
>
> <details><summary>Explored 3 files</summary>
>
> - Read `/tmp/epcheck`
> - Read `/tmp/epbuild2`
> - Read `./src/lib.rs`
>
> </details>
>
> - Ran `cargo check >/tmp/epcheck2 2>&1`
>
> - Ran `tail /tmp/epcheck2; tail /tmp/epbuild2; rg 'fn open\(|enum RawHeader' src/ocf.rs; rg 'ocf::Ocf|\bbytes\b' src/lib.rs|head -18; tail -22 Cargo.toml`
>
> - Ran `cat >/tmp/edit_ep.py <<'PY'
> p='src/lib.rs'
> s=open(p).read().replace('let mut container = match ocf::open','let container = match ocf::open').replace('    ocf::check_signatures','''    validate_container(container, options, report)
> }
>
> fn validate_container(mut container: ocf::Ocf, options: &Options, mut report: Report) -> Report {
>     ocf::check_signatures''',1).replace('Validate an EPUB file on disk','Validate a packaged EPUB or an unpacked EPUB directory').replace('    let mut report = validate_bytes_with_options(std::fs::read(path)?, options);','''    #[cfg(not(target_arch = "wasm32"))]
>     if path.metadata()?.is_dir() {
>         let mut report = Report::new();
>         let container = ocf::open_directory(path, &mut report)?;
>         return Ok(validate_container(container, options, report));
>     }
>     let mut report = validate_bytes_with_options(std::fs::read(path)?, options);''')
> open(p,'w').write(s)
> p='src/main.rs'
> s=open(p).read()
> s=s[:s.index('                // A directory is')]+s[s.index('                Err(e) => Err(format!("cannot read'):]
> s=s.replace('a directory, a broken symlink','an unreadable directory').replace('The input. The only input form; positional paths are','EPUB file or unpacked EPUB directory. Positional paths are').replace('    epubveri -i book.epub               #','    epubveri -i .                       # validate an unpacked book here\n    epubveri -i book.epub               #')
> open(p,'w').write(s)
> p='src/ocf.rs'
> s=open(p).read().replace('/// An opened EPUB container.', '''enum Source {
>     Zip(ZipArchive<Cursor<Vec<u8>>>),
>     #[cfg(not(target_arch = "wasm32"))]
>     Directory(cap_std::fs::Dir),
> }
>
> /// An opened EPUB container.''').replace('    archive: ZipArchive<Cursor<Vec<u8>>>,','    source: Source,')
> s=s.replace('''        let index = self.archive.index_for_name(name)?;
>         let read = self.inflate_index(index, limit);''','''        let read = match &mut self.source {
>             Source::Zip(archive) => {
>                 let index = archive.index_for_name(name)?;
>                 Self::inflate_index(archive, index, limit)
>             }
>             #[cfg(not(target_arch = "wasm32"))]
>             Source::Directory(root) => {
>                 // Only open exact names collected by the walk, even on a
>                 // case-insensitive filesystem. Never resolve arbitrary URLs.
>                 if name.ends_with('/') || self.names.binary_search_by(|n| n.as_str().cmp(name)).is_err() {
>                     return None;
>                 }
>                 root.open(name).and_then(|file| {
>                     let mut buf = Vec::new();
>                     file.take(limit).read_to_end(&mut buf)?;
>                     Ok(buf)
>                 }).map_err(|e| e.to_string())
>             }
>         };''').replace('fn inflate_index(&mut self,','fn inflate_index(archive: &mut ZipArchive<Cursor<Vec<u8>>>,').replace('self\n            .archive','archive')
> a=s.index('            // PKG-009/011/012')
> b=s.index('            names.push(name);',a)
> c=s.index('    {\n        let mut folded',b)
> d=s.index('    let mut ocf = Ocf {',c)
> code=s[a:b]
> s=s[:a]+s[b:c]+'''    Some(finish_open(Source::Zip(archive), names, first_name == "mimetype" && !first_stored, missing_local_headers, raw_header, report))
> }
>
> #[cfg(not(target_arch = "wasm32"))]
> pub(crate) fn open_directory(path: &std::path::Path, report: &mut Report) -> std::io::Result<Ocf> {
>     use std::io;
>     let root = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
>     let mut pending = vec![String::new()];
>     let mut names = Vec::new();
>     while let Some(prefix) = pending.pop() {
>         let entries = if prefix.is_empty() {root.entries()?} else {root.read_dir(&prefix)?};
>         for entry in entries {
>             let entry = entry?;
>             let leaf = entry.file_name().into_string().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "EPUB file names must be UTF-8"))?;
>             if leaf == ".git" { continue; }
>             let kind = entry.file_type()?;
>             let mut name = format!("{prefix}{leaf}");
>             if kind.is_dir() {
>                 name.push('/');
>                 pending.push(name.clone());
>             } else if !kind.is_file() {
>                 return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("'{name}' is a symbolic link or special file")));
>             }
>             names.push(name);
>         }
>     }
>     names.sort();
>     Ok(finish_open(Source::Directory(root), names, false, Vec::new(), None, report))
> }
>
> fn finish_open(source: Source, names: Vec<String>, mimetype_compressed: bool, missing_local_headers: Vec<String>, raw_header: Option<RawHeader>, report: &mut Report) -> Ocf {
>     let mut epub3_names = Vec::new();
>     let mut long_names_seen: HashSet<String> = HashSet::new();
>     for name in &names {
> '''+code.replace('segment, &name, report','segment, name, report')+'''    }
> '''+s[c:]
> s=s.replace('    let mut epub3_names = Vec::new();\n    let mut long_names_seen: HashSet<String> = HashSet::new();\n','',1).replace('let mut ocf = Ocf {\n        archive,','let mut ocf = Ocf {\n        source,').replace('mimetype_compressed: first_name == "mimetype" && !first_stored,','mimetype_compressed,').replace('    Some(ocf)\n}', '    ocf\n}',1)
> open(p,'w').write(s)
> PY
> python3 /tmp/edit_ep.py
> tail /tmp/epcheck2; tail /tmp/epbuild2; cargo fmt --all; git diff --stat`
>
> - Ran `cargo test --locked >/tmp/eptest 2>&1`
>
> - Ran `which rustfmt; find /nix/store ~/.rustup -name rustfmt 2>/dev/null|head; sed -n '1455,1538p' src/ocf.rs; rg 'temp_dir|\.extract\(' src/lib.rs; git diff Cargo.lock|grep '^-'|head; rg 'directory|unpacked' -g '*.rs'|grep -v 'src/'|head`
>
> </details>
>
> The directory reader is in place. It uses `cap-std` to keep reads inside the book root and rejects symbolic links and special files. I’ll now compare reports for packed and unpacked copies of the same book and check the CLI exit codes.
>
> <details><summary>Ran 8 commands</summary>
>
> - Ran `tail -25 /tmp/eptest; sed -n '1475,1528p' src/ocf.rs; rg 'temp_dir|\.extract\(' src/lib.rs; ls /nix/store/*rustfmt*/bin/rustfmt; git diff Cargo.lock|grep '^-'|head; rg 'fn extract\(' ~/.cargo/registry/src/*/zip-9.10.0/src/read* |head`
> - Ran `tail -18 /tmp/eptest; rg 'pub fn extract' ~/.cargo/registry/src/*/zip-9.10.0/src/read* |head; rg 'fn epub3_with_container' src/lib.rs -A41|tail -18; sed -n '750,801p' src/ocf.rs; rg 'directory|unpacked' -g '*.rs' |grep -v 'src/'|head; git status --short`
> - Ran `tail /tmp/eptest; rg 'fn .*\(|use ' src/lib.rs|grep -B6 'fn epub3_minimal'; rg 'struct Message|pub id' src/report.rs; ls /tmp/*rustfmt*; head -15 docs/USAGE.md`
> - Ran `python3 - <<'PY'
> p='src/lib.rs'
> s=open(p).read()
> i=s.index('    fn epub3_minimal()')
> i=s.rfind('\n\n',0,i)+2
> s=s[:i]+'''    #[cfg(not(target_arch = "wasm32"))]
>     #[test]
>     fn unpacked_book_uses_the_same_checks_and_relative_paths() {
>         use std::fs;
>
>         let dir = std::env::temp_dir().join(format!("epubveri-unpacked-{}", std::process::id()));
>         fs::create_dir(&dir).unwrap();
>         let book = epub3_minimal();
>         zip::ZipArchive::new(std::io::Cursor::new(&book))
>             .unwrap()
>             .extract(&dir)
>             .unwrap();
>         fs::create_dir(dir.join(".git")).unwrap();
>         fs::write(dir.join(".git/HEAD"), "ignored").unwrap();
>         let packed = crate::validate_bytes(book);
>         let unpacked = crate::validate_path(&dir).unwrap();
>         assert!(unpacked.is_valid());
>         assert_eq!(packed.render_human(), unpacked.render_human());
>
>         fs::write(dir.join("mimetype"), "wrong").unwrap();
>         let report = crate::validate_path(&dir).unwrap();
>         assert!(report.messages.iter().any(|m| m.id == "PKG-007"));
>         fs::remove_file(dir.join("mimetype")).unwrap();
>         assert!(crate::validate_path(&dir).unwrap().is_valid());
>
>         fs::write(dir.join("OEBPS/ch1.xhtml"), "<html>").unwrap();
>         let report = crate::validate_path(&dir).unwrap();
>         assert!(!report.is_valid());
>         assert!(report.messages.iter().any(|m| {
>             m.location.as_deref() == Some("OEBPS/ch1.xhtml") && m.xml_error.is_some()
>         }));
>         #[cfg(unix)]
>         {
>             std::os::unix::fs::symlink("..", dir.join("outside")).unwrap();
>             assert!(crate::validate_path(&dir).is_err());
>         }
>         fs::remove_dir_all(dir).unwrap();
>     }
>
> '''+s[i:]
> open(p,'w').write(s)
> PY
> rg 'pub fn render_human' src/report.rs; tail /tmp/eptest; ps -C rustc -o etime,pcpu|head`
> - Ran `cargo test --locked unpacked_book >/tmp/epunit 2>&1; cargo build --locked >/tmp/epbin 2>&1`
> - Ran `rg 'rustfmt' /tmp/ep* -g '*.log'|head; sed -n '1529,1541p;1625,1642p' src/ocf.rs; tail /tmp/eptest; rg 'directory|unpacked' -g '!*.rs' -g '!*.md' |cut -c1-100|head`
> - Ran `tail -20 /tmp/epunit; tail -4 /tmp/eptest; git diff src/lib.rs|head -60; ls */Cargo.lock`
> - Ran `cat /tmp/epunit|tail -22; tail /tmp/epbin; rg 'test result' /tmp/eptest; rg 'struct Ocf|archive:' src/ocf.rs; git diff --stat`
>
> </details>
>
> The new regression test passed. The packed and unpacked reports matched, a malformed chapter kept its relative path, and a symlink outside the book was rejected. I’ll finish the documentation and run the full suite with the new test included.
>
> <details><summary>Ran 8 commands</summary>
>
> - Ran `cat >/tmp/epfinish.py <<'PY'
> p='src/ocf.rs'
> s=open(p).read()
> a=s.index('    // OPF-060: two distinct entry names')
> b=s.index('    Some(finish_open',a)
> comment=s[a:b]
> s=s[:a]+s[b:]
> a=s.index('    let mut epub3_names = Vec::new();',s.index('fn finish_open'))
> b=s.index('            // PKG-009/011/012',a)
> c=s.index('    }\n    {\n        let mut folded',b)
> body=s[b:c].replace('long_names_seen','self.long_names_seen').replace('epub3_names.push','self.epub3_names.push')
> s=s[:a]+'''    let mut epub3_names = checked.epub3_names;
> '''+comment+s[c+6:]
> i=s.index('fn finish_open')
> j=s.index('    let mut epub3_names',i)
> s=s[:i]+'''#[derive(Default)]
> struct FilenameChecks {
>     epub3_names: Vec<Epub3Name>,
>     long_names_seen: HashSet<String>,
> }
>
> impl FilenameChecks {
>     fn check(&mut self, name: &String, report: &mut Report) {
> '''+''.join(line[4:] for line in body.splitlines(True))+'''    }
> }
>
> fn finish_open(
>     source: Source,
>     names: Vec<String>,
>     checked: FilenameChecks,
>     mimetype_compressed: bool,
>     missing_local_headers: Vec<String>,
>     raw_header: Option<RawHeader>,
>     report: &mut Report,
> ) -> Ocf {
> '''+s[j:]
> a=s.index('impl FilenameChecks')
> b=s.index('fn finish_open',a)
> s=s[:a]+s[a:b].replace('name: &String','name: &str').replace('name.as_str(),','name,').replace('name.clone()', 'name.to_string()')+s[b:]
> s=s.replace('    let mut first_name = String::new();','    let mut checked = FilenameChecks::default();\n    let mut first_name = String::new();').replace('            names.push(name);\n        } else if let Some(Ok(name))','            checked.check(&name, report);\n            names.push(name);\n        } else if let Some(Ok(name))')
> s=s.replace('    Some(finish_open(Source::Zip(archive), names, first_name == "mimetype" && !first_stored, missing_local_headers, raw_header, report))','''    Some(finish_open(
>         Source::Zip(archive),
>         names,
>         checked,
>         first_name == "mimetype" && !first_stored,
>         missing_local_headers,
>         raw_header,
>         report,
>     ))''').replace('        let entries = if prefix.is_empty() {root.entries()?} else {root.read_dir(&prefix)?};','''        let entries = if prefix.is_empty() {
>             root.entries()?
>         } else {
>             root.read_dir(&prefix)?
>         };
>         let mut empty = true;''').replace('            let leaf = entry.file_name().into_string().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "EPUB file names must be UTF-8"))?;\n            if leaf == ".git" { continue; }','''            let leaf = entry.file_name().into_string().map_err(|_| {
>                 io::Error::new(io::ErrorKind::InvalidData, "EPUB file names must be UTF-8")
>             })?;
>             if leaf == ".git" {
>                 continue;
>             }
>             empty = false;''').replace('                pending.push(name.clone());','                pending.push(name);\n                continue;').replace('                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("\'{name}\' is a symbolic link or special file")));','''                return Err(io::Error::new(
>                     io::ErrorKind::InvalidInput,
>                     format!("'{name}' is a symbolic link or special file"),
>                 ));''').replace('''    }
>     names.sort();
>     Ok(finish_open(Source::Directory(root), names, false, Vec::new(), None, report))''','''        // Nonempty directories are implicit in the file paths.
>         if empty && !prefix.is_empty() {
>             names.push(prefix);
>         }
>     }
>     names.sort();
>     let mut checked = FilenameChecks::default();
>     for name in &names {
>         checked.check(name, report);
>     }
>     Ok(finish_open(
>         Source::Directory(root),
>         names,
>         checked,
>         false,
>         Vec::new(),
>         None,
>         report,
>     ))''')
> s=s.replace('    fn inflate_index(archive: &mut ZipArchive<Cursor<Vec<u8>>>, index: usize, limit: u64) -> Result<Vec<u8>, String> {','''    fn inflate_index(
>         archive: &mut ZipArchive<Cursor<Vec<u8>>>,
>         index: usize,
>         limit: u64,
>     ) -> Result<Vec<u8>, String> {''').replace('    /// All entry names, in archive order.', '    /// Entry names in archive order, or sorted for a directory.').replace("if name.ends_with('/') || self.names.binary_search_by(|n| n.as_str().cmp(name)).is_err() {","""if name.ends_with('/')
>                     || self.names.binary_search_by(|n| n.as_str().cmp(name)).is_err()
>                 {""")
> open(p,'w').write(s)
> p='Cargo.toml'
> s=open(p).read()
> a=s.index('# opt-level 2')
> b=s.index('[target.',a)
> c=s.index('[profile.release]',b)
> open(p,'w').write(s[:a]+s[b:c]+s[a:b]+s[c:])
> PY
> python3 /tmp/epfinish.py; rg 'checked|FilenameChecks|self.long_names' src/ocf.rs|grep -E 'checked[., ]|FilenameChecks|self.long'|tail -16; git diff --check`
> - Ran `cargo test --locked >/tmp/epfinal 2>&1 && cargo build --locked >>/tmp/epfinal 2>&1`
> - Ran `sed -n '1590,1627p' src/ocf.rs; rg -n 'directory|directories|other file' AGENTS.md|tail -8; ls /tmp/ep*|head; rg 'fn epub3_with_container' src/lib.rs -A24|tail -10`
> - Ran `head /tmp/epfinal; ls /tmp/epub-env; sed -n '403,408p' AGENTS.md; git diff --stat; ls /tmp/epub-env/bin|head`
> - Ran ``python3 - <<'PY'
> def edit(p,a,b):
>  s=open(p).read()
>  assert a in s
>  open(p,'w').write(s.replace(a,b,1))
> edit('README.md',"It's also a Rust crate",'''For an unpacked book, run `epubveri -i .` in the directory containing
> `META-INF/container.xml`. No packaging step or extra flag is needed.
> [Directory validation](docs/USAGE.md#unpacked-books) skips ZIP-specific checks.
>
> It's also a Rust crate''')
> edit('docs/USAGE.md','## Pick the easiest option', '''## Unpacked books
>
> Run `epubveri -i .` at the root of the book, or pass its path from elsewhere.
> For example, `epubveri -i ./source -i ./dist/book.epub --format json` checks
> both the source directory and the packaged book.
>
> The CLI and Rust `validate_path` functions treat the directory as one book.
> Paths in findings are relative to that root. Keep build artifacts outside it.
> The validator ignores `.git` entries and rejects symbolic links and special
> files inside the tree. File names must be UTF-8.
>
> The validator checks `mimetype` contents if present. It skips archive extension,
> ZIP headers, entry order and compression checks. Check the finished `.epub`
> too before distributing it.
>
> ## Pick the easiest option''')
> edit('AGENTS.md','''- **It takes no unpacked directories.** Input is a packaged file, so
>   epubcheck's `-mode exp` has no equivalent. A directory gets exit code 2.
> ''','')
> edit('AGENTS.md','It reads no network and no other file.', 'It reads no network or files outside the supplied book.')
> edit('AGENTS.md','Positional paths are not accepted.', '''Positional paths are not accepted. The CLI and native `validate_path*` functions
> accept packaged files and unpacked book roots. Use `-i .` for epubcheck's
> `-mode exp .`. Directory reads skip `.git`, reject symlinks and special files,
> and check `mimetype` if present. ZIP and archive extension checks do not apply.''')
> edit('AGENTS.md','PKG-018 fatal. A directory','PKG-018 fatal. An unreadable directory')
> edit('docs/INTEGRATING.md','a directory, an I/O failure','an unreadable directory or another I/O failure')
> edit('docs/INTEGRATING.md','a missing file, a directory and a mistyped','a missing file, an unreadable input and a mistyped')
> edit('docs/INTEGRATING.md','missing file and a directory','missing file and an unreadable directory')
> edit('CHANGELOG.md','## [0.61.0]', '''## [Unreleased]
>
> ### Added
>
> - Validate an unpacked EPUB with `epubveri -i .` or the native Rust
>   `validate_path` functions ([#156](https://github.com/veripublica/epubveri/issues/156)).
>   Directories now receive a verdict. ZIP-specific checks apply only to packaged files.
>
> ## [0.61.0]''')
> PY
> tail /tmp/epfinal; git diff --check; git status --short``
> - Ran `cat >/tmp/epcli.py <<'PY'
> import re, json, subprocess, tempfile, pathlib,zipfile
> P=pathlib.Path
> binary=P('target/debug/epubveri').resolve()
> s=P('src/lib.rs').read_text().split('fn epub3_with_container')[1]
> with tempfile.TemporaryDirectory() as d:
>  root=P(d)/'book'
>  for key,path in [('CONTAINER','META-INF/container.xml'),('NAV','OEBPS/nav.xhtml'),('CH1','OEBPS/ch1.xhtml'),('OPF','OEBPS/content.opf')]:
>   f=root/path
>   f.parent.mkdir(parents=True,exist_ok=True)
>   f.write_text(re.search('const '+key+'崮'.replace('崮',': &str = r#"(.*?)"#;'),s,re.S)[1])
>  with zipfile.ZipFile(P(d)/'book.epub','w') as z:
>   z.writestr('mimetype','application/epub+zip')
>   for f in root.rglob('*'):
>    if f.is_file(): z.write(f,f.relative_to(root))
>  def check(expected):
>   r=subprocess.run([binary,'-i','.','-i','../book.epub','--format','json'],cwd=root,capture_output=True)
>   print(r.returncode,[x['status'] for x in json.loads(r.stdout)['inputs']])
>   assert r.returncode==expected
>  check(0)
>  (root/'OEBPS/ch1.xhtml').unlink()
>  check(1)
>  (root/'link').symlink_to('..')
>  check(2)
> PY
> tail -7 /tmp/epfinal; python3 /tmp/epcli.py; rg 'test result' /tmp/epfinal; git diff -w --stat`
> - Ran `tail /tmp/epfinal; ps -C find -o pid,etime,cmd |cut -c1-100|head; rg 'FAILED|warning:' /tmp/epfinal; git diff src/main.rs|head -33; sed -n '1510,1563p' src/ocf.rs`
> - Ran `tail -4 /tmp/epfinal; rg "test result" /tmp/epfinal; python3 /tmp/epcli.py`
>
> </details>
</details>

Implemented [issue #156](https://github.com/veripublica/epubveri/issues/156).

You can now validate an unpacked EPUB directly:

```sh
epubveri -i .
epubveri -i ./my-book --format json
```

- Automatically detects directories in the CLI and Rust library.
- Reuses existing validation rules and resource limits.
- Skips ZIP-specific checks and validates `mimetype` when present.
- Ignores `.git` metadata and rejects symbolic links and special files.

Updated documentation and added regression tests.

**Verification:** All 1,047 tests passed. CLI checks confirmed exit codes 0, 1, and 2 for valid, invalid, and unreadable inputs respectively.

`rustfmt` was unavailable in the environment. `git diff --check` passed.

> it should only check files that are actually reachable via META-INF/container.xml
>
>
>
> currently it fails on extra files which are symlinks with targets outside of the EPUB root dir (path traversal), but these extra files are source files which are not part of the final EPUB file, so they should not be checked
>
>
>
> example output:
> ```
> $ epubveri -i shawn-baker-die-fleischfresser-diaet-2021/
> error: cannot read shawn-baker-die-fleischfresser-diaet-2021/: 'tessdata_best/deu.traineddata' is a symbolic link or special file
> ```

<details><summary>6 previous messages</summary>

> I’ll trace how the validator discovers resources from `container.xml` and change directory validation so unrelated files and symlinks are left alone.
>
> <details><summary>Explored 3 files, 10 searches, ran a command</summary>
>
> <details><summary>Explored a file, 3 searches</summary>
>
> - Searched for `\.names\b|\.has\(` in `src`
> - Searched for `ocf|container`
> - Read `./src/lib.rs`
> - Searched for `manifest|find_rootfiles` in `opf.rs`
>
> </details>
>
> - Ran `sed -n '7270,7345p;9550,9600p' src/opf.rs; sed -n '1840,1945p' src/ocf.rs; rg -n 'resolve_href|fn resolve|let resolved =|check_epub3_names' src/opf.rs|grep -E 'fn |^7|^8'|head -25; rg -n 'ocf.read|href' src/renditions.rs|head -24; rg 'fn (peek|parse)' src/lib.rs|head; rg 'follow|symlink_metadata' ~/.cargo/registry/src/*/cap-std-*/src/fs/dir.rs|head`
>
> <details><summary>Explored 5 files, 7 searches</summary>
>
> - Searched for `fn (declared_resources_of|container_link_targets_silently|rootfiles)` in `opf.rs`
> - Searched for `check_epub3_names|find_rootfiles` in `lib.rs`
> - Read `./src/opf.rs`
> - Searched for `fn (check|open_directory)` in `ocf.rs`
> - Read `./src/ocf.rs`
> - Read `./src/opf.rs`
> - Searched for `fn .*rootfile` in `opf.rs`
> - Searched for `fn (is_external|strip_url_fragment)` in `opf.rs`
> - Searched for `declared_resources_of\(|container_link_targets_silently\(` in `opf.rs`
> - Read `./src/opf.rs`
> - Read `./src/ocf.rs`
> - Searched for `fn is_external` in `opf.rs`
>
> </details>
>
> </details>
>
> I found an existing helper that resolves manifest items and package metadata links for multiple renditions. I’ll reuse it to build the directory’s file list from the declared packages, without walking the source tree. Referenced symlinks will still be blocked.
>
> <details><summary>Explored a file, a search, ran 8 commands</summary>
>
> <details><summary>Explored a file, a search</summary>
>
> - Read `./src/opf.rs`
> - Searched for `fn check_signatures` in `ocf.rs`
>
> </details>
>
> - Ran ``cat >/tmp/epreach.py <<'PY'
> p='src/opf.rs'
> s=open(p).read().replace('fn container_link_targets_silently(', 'pub(crate) fn container_link_targets_silently(').replace('fn declared_resources_of(', 'pub(crate) fn declared_resources_of(')
> s=s.replace('out.insert(nfc(&resolve("", &href)));','out.insert(resolve("", &href));').replace('/// package\'s own directory and NFC-normalized. Reports nothing.',"/// package's own directory, preserving the spelling for filesystem lookup.").replace('.then(|| nfc(&resolve(&dir, &strip_url_fragment(href))))','.then(|| resolve(&dir, &strip_url_fragment(href)))')
> for fn in ['declared_resources_of(ocf, &rf)','container_link_targets_silently(ocf)']:
>  s=s.replace('declared.extend('+fn+');','declared.extend('+fn+'.iter().map(|p| nfc(p)));')
> open(p,'w').write(s)
> p='src/ocf.rs'
> s=open(p).read().replace('Only open exact names collected by the walk, even on a','Only open exact names declared by the book, even on a')
> a=s.index('    Some(finish_open(')
> b=s.index('#[derive(Default)]\nstruct FilenameChecks',a)
> c=s.index('fn finish_open(',b)
> d=s.index('    // OPF-060: two distinct',c)
> e=s.index('    // PKG-014: a directory entry',d)
> f=s.index('    let mut ocf = Ocf {',e)
> g=s.index('    // epubcheck\'s `OCFChecker.checkMimetypeFile`',f)
> h=s.index('    ocf\n}',g)
> init=s[f:g].replace('    let mut ocf = Ocf {','    Ocf {').replace('        names,','        names: Vec::new(),').replace('        epub3_names,','        epub3_names: Vec::new(),').replace('        mimetype_compressed,','        mimetype_compressed: false,').replace('        missing_local_headers,','        missing_local_headers: Vec::new(),').replace('    };','    }')
> s=s[:a]+'''    checked.check_collisions(&names, report);
> '''+s[e:f]+'''    let mut ocf = new_container(Source::Zip(archive));
>     ocf.names = names;
>     ocf.epub3_names = checked.epub3_names;
>     ocf.mimetype_compressed = first_name == "mimetype" && !first_stored;
>     ocf.missing_local_headers = missing_local_headers;
>
> '''+s[g:h]+'''    Some(ocf)
> }
>
> fn new_container(source: Source) -> Ocf {
> '''+init.rstrip()+'''
> }
>
> /// Build the file list from declarations only. A source tree can contain
> /// arbitrary build inputs, including links outside the publication.
> #[cfg(not(target_arch = "wasm32"))]
> pub(crate) fn open_directory(
>     path: &std::path::Path,
>     report: &mut Report,
> ) -> std::io::Result<(Ocf, Vec<String>)> {
>     let root = cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
>     let mut ocf = new_container(Source::Directory(root));
>     ocf.include_files(["META-INF/container.xml".to_string()])?;
>     let paths = find_rootfiles(&mut ocf, report);
>     ocf.include_files(paths.iter().cloned())?;
>
>     let mut resources = crate::opf::container_link_targets_silently(&mut ocf);
>     for path in &paths {
>         resources.extend(crate::opf::declared_resources_of(&mut ocf, path));
>     }
>     ocf.include_files(resources)?;
>
>     let mut checked = FilenameChecks::default();
>     for name in &ocf.names {
>         checked.check(name, report);
>     }
>     checked.check_collisions(&ocf.names, report);
>     ocf.epub3_names = checked.epub3_names;
>     Ok((ocf, paths))
> }
>
> #[cfg(not(target_arch = "wasm32"))]
> impl Ocf {
>     fn include_files(&mut self, files: impl IntoIterator<Item = String>) -> std::io::Result<()> {
>         use std::io;
>         let Source::Directory(root) = &self.source else {
>             unreachable!()
>         };
>         let mut files: Vec<_> = files.into_iter().collect();
>         files.sort();
>         files.dedup();
>         'file: for name in files {
>             // URL decoding may have introduced separators or dot segments.
>             // Never hand a parent, absolute path or platform prefix to the OS.
>             if name.contains(['\\\\', '\\0'])
>                 || name.split('/').any(|part| {
>                     matches!(part, "" | "." | "..") || std::path::Path::new(part).file_name().is_none()
>                 })
>             {
>                 continue;
>             }
>             let mut prefix = std::path::PathBuf::new();
>             for part in name.split('/') {
>                 prefix.push(part);
>                 let meta = match root.symlink_metadata(&prefix) {
>                     Ok(meta) => meta,
>                     Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
>                         continue 'file;
>                     }
>                     Err(e) => return Err(e),
>                 };
>                 if !meta.is_file() && !meta.is_dir() {
>                     return Err(io::Error::new(
>                         io::ErrorKind::InvalidInput,
>                         format!("'{}' is a symbolic link or special file", prefix.display()),
>                     ));
>                 }
>                 if meta.is_file() {
>                     if prefix == std::path::Path::new(&name) {
>                         self.names.push(name.clone());
>                     }
>                     continue 'file;
>                 }
>             }
>         }
>         self.names.sort();
>         self.names.dedup();
>         Ok(())
>     }
> }
>
> '''+s[b:c].rstrip()[:-1]+'''
>     fn check_collisions(&mut self, names: &[String], report: &mut Report) {
> '''+''.join('    '+line if line.strip() else line for line in s[d:s.index('    {\n        let mut folded',d)].splitlines(True))+s[s.index('        let mut folded',d):e].replace('for name in &names','for name in names').replace('epub3_names.push','self.epub3_names.push') .rstrip()[:-1]+'''    }
> }'''+s[h+len('    ocf\n}'):]
> open(p,'w').write(s)
> p='src/lib.rs'
> s=open(p).read().replace('let container = match ocf::open','let mut container = match ocf::open')
> a=s.index('    validate_container(container, options, report)')
> b=s.index('    // `encryption.xml`',a)
> s=s[:a]+'''    ocf::check_signatures(&mut container, &mut report);
>     let opf_paths = ocf::find_rootfiles(&mut container, &mut report);
>     validate_container(container, opf_paths, options, report)
> }
>
> fn validate_container(
>     mut container: ocf::Ocf,
>     opf_paths: Vec<String>,
>     options: &Options,
>     mut report: Report,
> ) -> Report {
> '''+s[b:]
> s=s.replace('let container = ocf::open_directory','let (container, paths) = ocf::open_directory').replace('return Ok(validate_container(container, options, report));','return Ok(validate_container(container, paths, options, report));')
> a=s.index('        fs::create_dir(dir.join(".git"))')
> b=s.index('        let packed',a)
> s=s[:a]+'''        fs::write(dir.join("extra source.opf"), "ignored").unwrap();
>         fs::write(dir.join("OEBPS/extra chapter.xhtml"), "<html>").unwrap();
>         fs::write(dir.join("META-INF/signatures.xml"), "ignored").unwrap();
>         fs::write(dir.join("mimetype"), "ignored").unwrap();
>         #[cfg(unix)]
>         {
>             fs::create_dir(dir.join("tessdata_best")).unwrap();
>             std::os::unix::fs::symlink("../../outside", dir.join("tessdata_best/deu.traineddata"))
>                 .unwrap();
>         }
> '''+s[b:]
> a=s.index('        fs::write(dir.join("mimetype"), "wrong")')
> b=s.index('        fs::write(dir.join("OEBPS/ch1.xhtml")',a)
> s=s[:a]+s[b:]
> s=s.replace('            std::os::unix::fs::symlink("..", dir.join("outside")).unwrap();','''            fs::remove_file(dir.join("OEBPS/ch1.xhtml")).unwrap();
>             let missing = crate::validate_path(&dir).unwrap();
>             assert!(missing.messages.iter().any(|m| m.id == "RSC-001"));
>             std::os::unix::fs::symlink("../../outside", dir.join("OEBPS/ch1.xhtml")).unwrap();''')
> open(p,'w').write(s)
> PY
> python3 /tmp/epreach.py; sed -n '1795,1816p' src/ocf.rs; git diff --check``
>
> - Ran `sed -n '1615,1677p;1772,1794p' src/ocf.rs; git diff --stat; rg 'fn (is_file_url|is_remote_url)' src/opf.rs`
>
> - Ran `python3 - <<'PY'
> p='src/ocf.rs'
> s=open(p).read().replace('            canonical.insert(key);\n        }\n        }','            canonical.insert(key);\n        }\n    }').replace('matches!(part, "" | "." | "..") || std::path::Path::new(part).file_name().is_none()', 'std::path::Path::new(part).file_name() != Some(std::ffi::OsStr::new(part))').replace("            for part in name.split('/') {\n                prefix.push(part);","            let mut parts = name.split('/').peekable();\n            while let Some(part) = parts.next() {\n                prefix.push(part);").replace('                    Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {','                    Err(e) if e.kind() == io::ErrorKind::NotFound => {').replace('                    if prefix == std::path::Path::new(&name) {\n                        self.names.push(name.clone());','                    if parts.peek().is_none() {\n                        self.names.push(name);')
> open(p,'w').write(s)
> PY
> cargo test --locked >/tmp/epreachlog 2>&1 && cargo build --locked >>/tmp/epreachlog 2>&1`
>
> - Ran `head /tmp/epreachlog; git diff src/opf.rs|head -85; rg 'unpacked|symlinks|mimetype.*present|build artifacts' docs/USAGE.md AGENTS.md README.md CHANGELOG.md|head -18; sed -n '1550,1618p' src/ocf.rs`
>
> - Ran `head /tmp/epreachlog; tail -4 /tmp/epreachlog; sed -n '14,30p' docs/USAGE.md; git status --short`
>
> - Ran ``ls -ld shawn*; tail -5 /tmp/epreachlog; rg 'error\[|FAILED' /tmp/epreachlog|head; python3 - <<'PY'
> p='docs/USAGE.md'
> s=open(p).read()
> a=s.index('Paths in findings')
> b=s.index('## Pick the easiest',a)
> s=s[:a]+'''Paths in findings are relative to that root. Validation starts at
> `META-INF/container.xml` and follows package documents, manifest items,
> local metadata links and rendition mappings. Unrelated source files, build
> artifacts and symlinks are ignored. A symbolic link or special file on a
> declared path is an input error.
>
> Check the finished `.epub` too before distributing it. Only the packaged
> book gets checks for `mimetype`, ZIP headers, entry order, compression,
> archive extension and files left out of the manifest.
>
> '''+s[b:]
> open(p,'w').write(s)
> p='AGENTS.md'
> s=open(p).read().replace('''Directory reads skip `.git`, reject symlinks and special files,
> and check `mimetype` if present. ZIP and archive extension checks do not apply.''','''Directory reads follow only the packages and mappings declared by
> `META-INF/container.xml` and the packages' manifest items and metadata links.
> Symlinks and special files on those paths are rejected. Unrelated files are
> ignored. ZIP, `mimetype` and archive extension checks apply to packaged books.''')
> open(p,'w').write(s)
> p='CHANGELOG.md'
> s=open(p).read().replace('  Directories now receive a verdict. ZIP-specific checks apply only to packaged files.', '''  Validation follows declarations from `META-INF/container.xml`, ignoring
>   unrelated source files and symlinks. ZIP checks apply only to packaged files.''')
> open(p,'w').write(s)
> PY``
>
> - Ran `tail /tmp/epreachlog; ps -C rustc -o etime,pcpu,rss|head; ls -l shawn*/META-INF/container.xml; git diff --check; git status --short`
>
> - Ran `tail -8 /tmp/epreachlog; ps -C cargo -o etime,pcpu,args|head; cat shawn*/META-INF/container.xml; df -h .`
>
> </details>
>
> I found the example book linked in the workspace. I’ll run the updated CLI against it and check the JSON report for any findings about `tessdata_best` or other undeclared files.
>
> <details><summary>Ran 4 commands</summary>
>
> - Ran `rg 'FAILED|unpacked_book|test result' /tmp/epreachlog; tail -2 /tmp/epreachlog; wc -c shawn*/OEBPS/content.opf; ls -l shawn*/tessdata_best/deu.traineddata; git diff --stat`
> - Ran `cargo build --locked && target/debug/epubveri -i shawn-baker-die-fleischfresser-diaet-2021/ --format json >/tmp/epverified.json; echo status=$?; python3 - <<'PY'
> import json,collections
> s=open('/tmp/epverified.json').read()
> r=json.loads(s)['inputs'][0]
> print(r.keys(),r.get('error'),r.get('summary'), 'tessdata_best' in s)
> print(collections.Counter(m.get('code') for m in r.get('items',[])))
> PY`
> - Ran `rg 'FAILED|unpacked_book|test result' /tmp/epreachlog; tail -4 /tmp/epreachlog; ls -l /tmp/epverified.json; sed -n '1630,1665p' src/ocf.rs`
> - Ran `tail -8 /tmp/epreachlog; rg 'test result' /tmp/epreachlog; git diff --check`
>
> </details>
</details>

Fixed. Directory validation now starts at `META-INF/container.xml` and follows declared packages and resources without scanning the entire source tree.

Unrelated files and symlinks are ignored. Symlinks on declared resource paths remain blocked.

**Verified against your actual example book:** exit code 0, zero errors and zero warnings. The `tessdata_best/deu.traineddata` symlink is ignored.

All 1,047 tests passed, including the updated regression test.
