//! An unpacked EPUB, a directory that holds one book, read as the container
//! it would be packed into.
//!
//! [`Unpacked`] is a ZIP archive that exists nowhere: its headers are made
//! here and kept in memory, about a hundred bytes a file, and the files'
//! contents are read from disk when a check asks for them. Every check sees
//! the archive it always sees, so a directory and its `.epub` cannot be
//! judged by different code. The faults only a real archive has, such as a
//! compressed `mimetype`, cannot occur in it.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// What a version control system or a file manager leaves in a directory.
/// Nobody packs these into a book, and as entries of one they would draw
/// findings that say nothing about it. Any other name is the book's own,
/// a hidden one too.
const NOT_THE_BOOKS: &[&str] = &[
    ".git",
    ".gitignore",
    ".gitattributes",
    ".gitmodules",
    ".github",
    ".hg",
    ".hgignore",
    ".svn",
    ".DS_Store",
    "__MACOSX",
    "Thumbs.db",
    "desktop.ini",
];

enum Part {
    Header(Vec<u8>),
    File(PathBuf),
}

pub(crate) struct Unpacked {
    /// Where each part starts, and the part.
    parts: Vec<(u64, Part)>,
    len: u64,
    pos: u64,
    /// The file read last, so a book of small reads opens each file once.
    open: Option<(usize, File)>,
}

struct Entry {
    name: Vec<u8>,
    path: PathBuf,
    size: u64,
}

impl Unpacked {
    /// The files in `root`, as entries. A symbolic link is an error: packing
    /// would follow it, and it can name anything on the disk.
    pub(crate) fn open(root: &Path) -> Result<Unpacked> {
        if !root.join("mimetype").exists() && !root.join("META-INF").exists() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "this directory is not an unpacked EPUB: it has neither a mimetype file nor a \
                 META-INF directory. A folder of books is not accepted; give each book with its \
                 own -i",
            ));
        }
        let mut entries = Vec::new();
        collect(root, b"", 0, &mut entries)?;
        // `mimetype` first, as in a package, and the rest in one order on
        // every file system.
        entries.sort_by(|a, b| {
            (a.name != b"mimetype", &a.name).cmp(&(b.name != b"mimetype", &b.name))
        });
        let too_large = || Error::new(ErrorKind::InvalidInput, "the directory is too large");
        let count = u16::try_from(entries.len())
            .ok()
            .filter(|n| *n < u16::MAX)
            .ok_or_else(too_large)?;

        let mut parts = Vec::with_capacity(entries.len() * 2 + 1);
        let mut directory = Vec::new();
        let mut at = 0u64;
        for e in entries {
            let offset = u32::try_from(at).map_err(|_| too_large())?;
            let size = u32::try_from(e.size)
                .ok()
                .filter(|s| *s < u32::MAX)
                .ok_or_else(too_large)?;
            let name_len = u16::try_from(e.name.len()).map_err(|_| too_large())?;
            // Version 1.0, the name in UTF-8, stored, no time, and no CRC:
            // nothing here compares it, as in epubcheck.
            let mut shared = Vec::with_capacity(26);
            for field in [10u16, 0x0800, 0, 0, 0x21] {
                shared.extend(field.to_le_bytes());
            }
            for field in [0u32, size, size] {
                shared.extend(field.to_le_bytes());
            }
            shared.extend(name_len.to_le_bytes());
            shared.extend(0u16.to_le_bytes());

            let mut local = b"PK\x03\x04".to_vec();
            local.extend(&shared);
            local.extend(&e.name);

            directory.extend(b"PK\x01\x02");
            directory.extend(10u16.to_le_bytes());
            directory.extend(&shared);
            directory.extend([0; 10]);
            directory.extend(offset.to_le_bytes());
            directory.extend(&e.name);

            let header = local.len() as u64;
            parts.push((at, Part::Header(local)));
            if e.size > 0 {
                parts.push((at + header, Part::File(e.path)));
            }
            at += header + e.size;
        }
        let offset = u32::try_from(at).map_err(|_| too_large())?;
        let size = u32::try_from(directory.len()).map_err(|_| too_large())?;
        directory.extend(b"PK\x05\x06\0\0\0\0");
        directory.extend(count.to_le_bytes());
        directory.extend(count.to_le_bytes());
        directory.extend(size.to_le_bytes());
        directory.extend(offset.to_le_bytes());
        directory.extend([0; 2]);
        let len = at + directory.len() as u64;
        parts.push((at, Part::Header(directory)));
        Ok(Unpacked {
            parts,
            len,
            pos: 0,
            open: None,
        })
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    /// The files the book's bytes come from.
    pub(crate) fn files(&self) -> impl Iterator<Item = &Path> {
        self.parts.iter().filter_map(|(_, p)| match p {
            Part::File(path) => Some(path.as_path()),
            Part::Header(_) => None,
        })
    }
}

/// Add what `dir` holds, `prefix` being its own name as an entry's. An empty
/// directory is an entry of its own.
fn collect(dir: &Path, prefix: &[u8], depth: usize, out: &mut Vec<Entry>) -> Result<()> {
    if depth > 100 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("{} is nested too deep", dir.display()),
        ));
    }
    let mut empty = true;
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let file_name = item.file_name();
        if NOT_THE_BOOKS.iter().any(|n| file_name == *n) {
            continue;
        }
        empty = false;
        let path = item.path();
        let mut name = prefix.to_vec();
        name.extend(file_name.as_encoded_bytes());
        let kind = item.file_type()?;
        if kind.is_dir() {
            name.push(b'/');
            collect(&path, &name, depth + 1, out)?;
        } else if kind.is_file() {
            let size = item.metadata()?.len();
            out.push(Entry { name, path, size });
        } else {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "{} is a symbolic link or a special file; an EPUB holds only files",
                    path.display()
                ),
            ));
        }
    }
    if empty && !prefix.is_empty() {
        out.push(Entry {
            name: prefix.to_vec(),
            path: dir.to_path_buf(),
            size: 0,
        });
    }
    Ok(())
}

impl Read for Unpacked {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        if self.pos >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let at = self.parts.partition_point(|(start, _)| *start <= self.pos) - 1;
        let (start, part) = &self.parts[at];
        let end = self.parts.get(at + 1).map_or(self.len, |(next, _)| *next);
        let within = self.pos - start;
        let n = usize::try_from(end - self.pos).map_or(buf.len(), |left| left.min(buf.len()));
        let n = match part {
            Part::Header(bytes) => {
                let from = within as usize;
                buf[..n].copy_from_slice(&bytes[from..from + n]);
                n
            }
            Part::File(path) => {
                let file = match &mut self.open {
                    Some((open, file)) if *open == at => file,
                    slot => &mut slot.insert((at, File::open(path)?)).1,
                };
                file.seek(SeekFrom::Start(within))?;
                match file.read(&mut buf[..n])? {
                    // Shorter than when it was listed; `Watch` says so too.
                    0 => return Err(ErrorKind::UnexpectedEof.into()),
                    n => n,
                }
            }
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Unpacked {
    fn seek(&mut self, pos: SeekFrom) -> Result<u64> {
        let to = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = to.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
