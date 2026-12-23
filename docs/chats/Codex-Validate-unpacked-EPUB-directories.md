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
