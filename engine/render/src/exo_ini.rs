//! CExoIni's reader and writer, the game (the entry reader) and
//! (CExoIniInternal::WriteIniEntry), ported over instruction for instruction.
//!
//! The cache: the object remembers the file name it loaded (`CompareNoCase` against the name given:
//! another name destroys the list) and loads only while the list is empty. Reading and writing both
//! go through the cached list; the writer changes the list and then rewrites the whole file with
//! `fopen("w")` and one `fprintf("%s")` per header and per line (text mode: every `\n` goes out as
//! `\r\n`).
//!
//! The writer's arguments are CExoStrings, copied with `sprintf("%s")` into buffers on its stack
//! the tests for a missing key or value (which would remove the section or the key) compare those
//! buffers' addresses with null and are never taken. A new key goes to the head of its section's
//! body, a new section goes at the end as `"\n[" + name + "]\n"` (a blank line first), a changed key
//! keeps its place. Names are compared with `strcmp`: with case, no trimming.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// A node of the cached list: the header line and the lines under it, each with its `\n`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IniNode {
    pub header: Vec<u8>,
    pub body: Vec<Vec<u8>>,
}

/// Where the ini file's bytes come from and go to (`fopen` "r" and "w").
pub trait IniFiles {
    /// The file's bytes, None when `fopen(name, "r")` fails.
    fn read(&mut self, name: &str) -> Option<Vec<u8>>;
    /// `fopen(name, "w")` and the bytes; false when the file cannot be opened for writing.
    fn write(&mut self, name: &str, bytes: &[u8]) -> bool;
}

/// Files held in memory (tests, the viewer's text-only paths).
#[derive(Clone, Debug, Default)]
pub struct MemFiles {
    pub files: BTreeMap<String, Vec<u8>>,
    /// Names `fopen("w")` refuses (a read-only file).
    pub read_only: Vec<String>,
}

impl IniFiles for MemFiles {
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        self.files.get(name).cloned()
    }
    fn write(&mut self, name: &str, bytes: &[u8]) -> bool {
        if self.read_only.iter().any(|n| n == name) {
            return false;
        }
        self.files.insert(name.to_string(), bytes.to_vec());
        true
    }
}

/// Files on disk.
pub struct DiskFiles;

impl IniFiles for DiskFiles {
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(Path::new(name)).ok()
    }
    fn write(&mut self, name: &str, bytes: &[u8]) -> bool {
        std::fs::write(Path::new(name), bytes).is_ok()
    }
}

/// `_flag` bits: _IOREAD, _IOMYBUF, _IOEOF, _IOCTRLZ.
const IOREAD: u32 = 1;
const IOMYBUF: u32 = 8;
const IOEOF: u32 = 0x10;
const IOCTRLZ: u32 = 0x2000;
/// `osfile` bits: FEOFLAG (a Ctrl-Z was read), FCRLF (the last read began with a `\n`), FTEXT.
const FEOFLAG: u8 = 2;
const FCRLF: u8 = 4;
const FTEXT: u8 = 0x80;

/// A file opened "r" by the game's CRT (Visual Studio 2008): the stream (`_ptr`, `_cnt`, `_base`
/// `_flag`, `_bufsiz`) and its descriptor (the OS position, `osfile`), as `_fgets`, `_filbuf`
/// `_read_nolock`, `_ftell_nolock` and `_fseek_nolock` change them.
struct CrtStream<'a> {
    raw: &'a [u8],
    /// The OS file position (SetFilePointer, ReadFile).
    os: usize,
    /// The buffer's translated bytes from `_base`, the next one's index (`_ptr`), the count left.
    buf: Vec<u8>,
    ptr: usize,
    cnt: i32,
    flag: u32,
    bufsiz: usize,
    osfile: u8,
}

impl<'a> CrtStream<'a> {
    /// What fopen(name, "r") leaves: no buffer yet, _IOREAD, FOPEN | FTEXT.
    fn open(raw: &'a [u8]) -> Self {
        CrtStream { raw, os: 0, buf: Vec::new(), ptr: 0, cnt: 0, flag: IOREAD, bufsiz: 0, osfile: FTEXT | 1 }
    }

    /// ReadFile of `n` bytes at the OS position (none past the end).
    fn read_file(&mut self, n: usize) -> &'a [u8] {
        let raw: &'a [u8] = self.raw;
        if self.os >= raw.len() {
            return &[];
        }
        let got = &raw[self.os..(self.os + n).min(raw.len())];
        self.os += got.len();
        got
    }

    /// `_read_nolock` in ANSI text mode on a disk file: nothing once FEOFLAG is set; else
    /// a read of `n` bytes, FCRLF set when it begins with a `\n`, CR LF turned into `\n`, a lone CR
    /// kept, a Ctrl-Z ending the text (FEOFLAG). A CR that ends the chunk peeks at the next byte with
    /// a one-byte read: a `\n` is taken with it only when the CR is the chunk's first output, else the
    /// peeked byte goes back (`_lseeki64(-1, FILE_CURRENT)`) and the CR is dropped before a `\n` (the
    /// `\n` is the next read's first byte) and kept before anything else.
    fn read(&mut self, n: usize) -> Vec<u8> {
        if self.osfile & FEOFLAG != 0 {
            return Vec::new();
        }
        let chunk = self.read_file(n);
        if chunk.first() == Some(&b'\n') {
            self.osfile |= FCRLF;
        } else {
            self.osfile &= !FCRLF;
        }
        let mut out = Vec::with_capacity(chunk.len());
        let mut p = 0;
        while p < chunk.len() {
            match chunk[p] {
                0x1a => {
                    self.osfile |= FEOFLAG;
                    break;
                }
                b'\r' if p + 1 < chunk.len() => {
                    if chunk[p + 1] == b'\n' {
                        out.push(b'\n');
                        p += 2;
                    } else {
                        out.push(b'\r');
                        p += 1;
                    }
                }
                b'\r' => {
                    p += 1;
                    match self.read_file(1).first().copied() {
                        None => out.push(b'\r'),
                        Some(b'\n') if out.is_empty() => out.push(b'\n'),
                        Some(c) => {
                            self.os -= 1;
                            if c != b'\n' {
                                out.push(b'\r');
                            }
                        }
                    }
                }
                b => {
                    out.push(b);
                    p += 1;
                }
            }
        }
        out
    }

    /// `_filbuf`: the buffer refilled (0x1000 bytes from `_getbuf` the first time; the
    /// size an fseek left, 0x200, then back to 0x1000), its first byte; None at the end (_IOEOF).
    /// A fill that met a Ctrl-Z sets _IOCTRLZ, which stays.
    fn filbuf(&mut self) -> Option<u8> {
        self.flag |= IOREAD;
        if self.flag & 0x10c == 0 {
            self.flag |= IOMYBUF;
            self.bufsiz = 0x1000;
        }
        self.ptr = 0;
        self.buf = self.read(self.bufsiz);
        if self.buf.is_empty() {
            self.flag |= IOEOF;
            self.cnt = 0;
            return None;
        }
        self.cnt = self.buf.len() as i32;
        if self.osfile & (FTEXT | FEOFLAG) == FTEXT | FEOFLAG {
            self.flag |= IOCTRLZ;
        }
        if self.bufsiz == 0x200 && self.flag & IOMYBUF != 0 {
            self.bufsiz = 0x1000;
        }
        self.cnt -= 1;
        self.ptr = 1;
        Some(self.buf[0])
    }

    /// `_fgets(buf, size)`: at most size-1 bytes, through a `\n`; None when the end comes
    /// before any byte.
    fn fgets(&mut self, size: usize) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut left = size;
        loop {
            left -= 1;
            if left == 0 {
                break;
            }
            self.cnt -= 1;
            let c = if self.cnt < 0 {
                self.filbuf()
            } else {
                self.ptr += 1;
                Some(self.buf[self.ptr - 1])
            };
            let Some(c) = c else {
                if out.is_empty() {
                    return None;
                }
                break;
            };
            out.push(c);
            if c == b'\n' {
                break;
            }
        }
        Some(out)
    }

    /// `_ftell_nolock` of a text-mode read stream: the OS position less what the buffer
    /// holds, every `\n` counted as two bytes. At the file's end the buffer's bytes and `\n`s (and one
    /// for _IOCTRLZ) are taken off; elsewhere the size of the read that filled it (0x200 for a buffer
    /// of at most 0x200 bytes, else `_bufsiz`; one more when FCRLF is set). Then the bytes and `\n`s
    /// read from the buffer are added.
    fn ftell(&mut self) -> i64 {
        if self.cnt < 0 {
            self.cnt = 0;
        }
        let mut filepos = self.os as i64;
        if self.flag & 0x108 == 0 {
            return filepos - i64::from(self.cnt);
        }
        let newlines = |b: &[u8]| b.iter().filter(|&&c| c == b'\n').count() as i64;
        let mut offset = self.ptr as i64 + newlines(&self.buf[..self.ptr]);
        if filepos == 0 {
            return offset;
        }
        if self.flag & IOREAD != 0 {
            if self.cnt == 0 {
                offset = 0;
            } else {
                let total = self.ptr + self.cnt as usize;
                let rdcnt = if self.raw.len() as i64 == filepos {
                    total as i64 + newlines(&self.buf[..total]) + i64::from(self.flag & IOCTRLZ != 0)
                } else {
                    let size = if total <= 0x200 && self.flag & IOMYBUF != 0 { 0x200 } else { self.bufsiz as i64 };
                    size + i64::from(self.osfile & FCRLF != 0)
                };
                filepos -= rdcnt;
            }
        }
        offset + filepos
    }

    /// `_fseek(-(n), SEEK_CUR)`: _IOEOF cleared, the offset made a
    /// position with `_ftell`, the buffer emptied (`__flush`), the next fill made 0x200 bytes, the OS
    /// position set (`_lseek_nolock`, which clears FEOFLAG) unless it is negative (SetFilePointer
    /// refuses it: the position stays where the last read left it).
    fn seek_back(&mut self, n: usize) {
        self.flag &= !IOEOF;
        let target = self.ftell() - n as i64;
        self.ptr = 0;
        self.cnt = 0;
        if self.flag & IOREAD != 0 && self.flag & IOMYBUF != 0 {
            self.bufsiz = 0x200;
        }
        if let Ok(at) = usize::try_from(target) {
            self.os = at;
            self.osfile &= !FEOFLAG;
        }
    }
}

/// CExoString::operator=(char *): the text up to the first NUL.
fn cstr(line: &[u8]) -> &[u8] {
    &line[..line.iter().position(|&b| b == 0).unwrap_or(line.len())]
}

/// The loop of both functions: the list of nodes a file's bytes make. the game's loop never ends
/// when a seek puts the stream back in a state it was in after an earlier seek (it then reads the
/// same lines forever); this stops there, with the nodes read so far.
pub fn parse_file(raw: &[u8]) -> Vec<IniNode> {
    load(raw).0
}

/// Whether the game's loader never ends on these bytes (the stream's state after a seek repeats).
pub fn loader_never_ends(raw: &[u8]) -> bool {
    load(raw).1
}

fn load(raw: &[u8]) -> (Vec<IniNode>, bool) {
    let mut f = CrtStream::open(raw);
    let mut nodes = Vec::new();
    let mut seen = HashSet::new();
    while let Some(line) = f.fgets(0x200) {
        let mut node = IniNode { header: cstr(&line).to_vec(), body: Vec::new() };
        if line[0] == b'[' {
            let mut ended_by_header = None;
            while let Some(l) = f.fgets(0x200) {
                if l[0] == b'[' {
                    ended_by_header = Some(l);
                    break;
                }
                node.body.push(cstr(&l).to_vec());
            }
            if let Some(last) = ended_by_header {
                // _fseek(f, -(strlen(buf) + 1), SEEK_CUR)
                f.seek_back(cstr(&last).len() + 1);
                nodes.push(node);
                if !seen.insert((f.os, f.flag, f.osfile)) {
                    return (nodes, true);
                }
                continue;
            }
        }
        nodes.push(node);
    }
    (nodes, false)
}

/// The text a node list writes: every string with `fprintf("%s")` in text mode.
pub fn render(nodes: &[IniNode]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut put = |s: &[u8]| {
        for &b in s {
            if b == b'\n' {
                out.push(b'\r');
            }
            out.push(b);
        }
    };
    for n in nodes {
        put(&n.header);
        for l in &n.body {
            put(l);
        }
    }
    out
}

fn section_name(header: &[u8]) -> Vec<u8> {
    let mut buf = cstr(header).to_vec();
    buf.push(0);
    if let Some(i) = buf.iter().position(|&b| b == b']') {
        buf[i] = 0;
    }
    let text = &buf[..buf.iter().position(|&b| b == 0).unwrap_or(buf.len())];
    let start = text.iter().position(|&b| b == b'[').map_or(1, |i| i + 1);
    let rest = buf.get(start..).unwrap_or(&[]);
    rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())].to_vec()
}

/// The part of a body line before its first '=' (the whole line without one).
fn key_of(line: &[u8]) -> Vec<u8> {
    let l = cstr(line);
    l[..l.iter().position(|&b| b == b'=').unwrap_or(l.len())].to_vec()
}

/// CExoIniInternal: the cached list and the name it was loaded from.
#[derive(Clone, Debug, Default)]
pub struct ExoIni {
    pub name: String,
    pub nodes: Vec<IniNode>,
}

impl ExoIni {
    /// CExoIniInternal::Destroy: the list freed, the name emptied.
    pub fn destroy(&mut self) {
        self.nodes.clear();
        self.name.clear();
    }

    /// The first lines of both functions: another file name destroys the cache (CompareNoCase
    /// returns 1 for equal names, both empty included).
    fn same_name(&self, file: &str) -> bool {
        self.name.eq_ignore_ascii_case(file)
    }

    /// The reader, : the value of `key` under `[section]` of `file`, None when the file
    /// does not open (before any list exists), the section is missing or the key is. The value is
    /// the text after the first '=', its last character dropped when that is a '\n'.
    pub fn read_entry(&mut self, files: &mut dyn IniFiles, file: &str, section: &str, key: &str) -> Option<Vec<u8>> {
        if !self.same_name(file) {
            self.destroy();
        }
        if self.nodes.is_empty() {
            self.name = file.to_string();
            let raw = files.read(file)?;
            self.nodes = parse_file(&raw);
        }
        let node = self.nodes.iter().find(|n| section_name(&n.header) == section.as_bytes())?;
        let line = node.body.iter().find(|l| key_of(l) == key.as_bytes())?;
        let l = cstr(line);
        let at = l.iter().position(|&b| b == b'=')?;
        let mut v = l[at + 1..].to_vec();
        if v.last() == Some(&b'\n') {
            v.pop();
        }
        Some(v)
    }

    pub fn write_entry(&mut self, files: &mut dyn IniFiles, file: &str, section: &str, key: &str, value: &str) -> bool {
        if !self.same_name(file) {
            self.destroy();
        }
        if self.nodes.is_empty() {
            self.name = file.to_string();
            let raw = match files.read(file) {
                Some(raw) => raw,
                // fopen "r" failed: fopen "w" makes the file, or the function ends.
                None => {
                    if !files.write(file, &[]) {
                        return false;
                    }
                    Vec::new()
                }
            };
            self.nodes = parse_file(&raw);
        }
        let found = self.nodes.iter().position(|n| section_name(&n.header) == section.as_bytes());
        match found {
            None => {
                let mut line = format!("{key}={value}").into_bytes();
                line.push(b'\n');
                let header = format!("\n[{section}]\n").into_bytes();
                // AddHead on the new body, AddTail on the list of sections.
                self.nodes.push(IniNode { header, body: vec![line] });
            }
            Some(i) => {
                let body = &mut self.nodes[i].body;
                match body.iter().position(|l| key_of(l) == key.as_bytes()) {
                    None => {
                        let mut line = format!("{key}={value}").into_bytes();
                        line.push(b'\n');
                        body.insert(0, line);
                    }
                    Some(j) => {
                        let old = cstr(&body[j]).to_vec();
                        let mut line = match old.iter().position(|&b| b == b'=') {
                            // strcpy(p + 1, value); *p = '='
                            Some(p) => old[..=p].to_vec(),
                            // strcat(buf, "="); strcat(buf, value)
                            None => [old, b"=".to_vec()].concat(),
                        };
                        line.extend_from_slice(value.as_bytes());
                        line.push(b'\n');
                        body[j] = line;
                    }
                }
            }
        }
        files.write(file, &render(&self.nodes))
    }
}

/// One WriteIniEntry on ini text held in memory (a fresh cache, the file `swkotor2.ini`): the
/// bytes the engine would leave in the file, as text (lossy for bytes that are not UTF-8).
pub fn write_text(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut files = MemFiles::default();
    files.files.insert("swkotor2.ini".into(), text.as_bytes().to_vec());
    ExoIni::default().write_entry(&mut files, "swkotor2.ini", section, key, value);
    String::from_utf8_lossy(&files.files["swkotor2.ini"]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = "swkotor2.ini";

    fn files(text: &str) -> MemFiles {
        let mut m = MemFiles::default();
        m.files.insert(F.into(), text.as_bytes().to_vec());
        m
    }

    fn text(m: &MemFiles) -> String {
        String::from_utf8(m.files[F].clone()).unwrap()
    }

    /// : the file is written back whole in text mode, so every line ends CR LF, and a key
    /// that exists keeps its line.
    #[test]
    fn an_existing_key_is_replaced_in_place() {
        let mut m = files("[A]\r\nx=1\r\ny=2\r\n\r\n[B]\r\nz=3\r\n");
        let mut ini = ExoIni::default();
        assert!(ini.write_entry(&mut m, F, "A", "y", "9"));
        assert_eq!(text(&m), "[A]\r\nx=1\r\ny=9\r\n\r\n[B]\r\nz=3\r\n");
    }

    /// A key the section lacks goes to the head of its body (AddHead), a section the file lacks to
    /// the end, preceded by the blank line of "\n[" and followed by "]\n".
    #[test]
    fn a_new_key_goes_to_the_section_head_and_a_new_section_to_the_end() {
        let mut m = files("[A]\r\nx=1\r\n\r\n[B]\r\nz=3\r\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "B", "w", "4");
        assert_eq!(text(&m), "[A]\r\nx=1\r\n\r\n[B]\r\nw=4\r\nz=3\r\n");
        ini.write_entry(&mut m, F, "C", "k", "v");
        assert_eq!(text(&m), "[A]\r\nx=1\r\n\r\n[B]\r\nw=4\r\nz=3\r\n\r\n[C]\r\nk=v\r\n");
    }

    /// strcmp: the key and the section are compared with case and the key only within its section.
    #[test]
    fn names_are_compared_with_case_and_within_their_section() {
        let mut m = files("[A]\r\nx=1\r\n[B]\r\nz=3\r\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "B", "x", "5");
        ini.write_entry(&mut m, F, "B", "Z", "6");
        ini.write_entry(&mut m, F, "b", "q", "7");
        assert_eq!(text(&m), "[A]\r\nx=1\r\n[B]\r\nZ=6\r\nx=5\r\nz=3\r\n\r\n[b]\r\nq=7\r\n");
    }

    /// the game's key and value are CExoStrings copied into stack buffers: an empty one is written as
    /// it is (the null tests that would remove a section or a key are never taken).
    #[test]
    fn an_empty_key_or_value_is_written_as_it_is() {
        let mut m = files("[A]\r\nx=1\r\ny=2\r\n[B]\r\nz=3\r\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "A", "x", "");
        assert_eq!(text(&m), "[A]\r\nx=\r\ny=2\r\n[B]\r\nz=3\r\n");
        ini.write_entry(&mut m, F, "A", "", "");
        assert_eq!(text(&m), "[A]\r\n=\r\nx=\r\ny=2\r\n[B]\r\nz=3\r\n");
    }

    #[test]
    fn a_file_with_bare_newlines_reads_pieces_of_earlier_lines_again() {
        let mut m = files("[A]\nx=1\n[B]\nz=3\n[C]\nq=4\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "A", "x", "2");
        assert_eq!(text(&m), "[A]\r\nx=2\r\nx=1\r\n[B]\r\nz=3\r\n3\r\n[C]\r\nq=4\r\n");
        // The next call uses the cached list: nothing is added again.
        ini.write_entry(&mut m, F, "A", "x", "3");
        assert_eq!(text(&m), "[A]\r\nx=3\r\nx=1\r\n[B]\r\nz=3\r\n3\r\n[C]\r\nq=4\r\n");
        // Written back with CR LF ends, the pieces read again belong to the sections above them.
        let mut again = ExoIni::default();
        assert_eq!(again.read_entry(&mut m, F, "B", "z"), Some(b"3".to_vec()));
        assert_eq!(again.nodes[0].body, vec![b"x=3\n".to_vec(), b"x=1\n".to_vec()]);
        assert_eq!(again.nodes[1].body, vec![b"z=3\n".to_vec(), b"3\n".to_vec()]);
    }

    /// With bare `\n` ends and more lines after a later header than bytes in the section before it
    /// the seek goes back before that section's header every time: the game's loader never ends.
    /// parse_file stops at the first repeat of the stream's state after a seek.
    #[test]
    fn a_loader_that_would_never_end_stops_at_the_first_repeat() {
        let raw = b"[A]\nx=1\n[B]\n[C]\na=1\nb=2\nc=3\nd=4\ne=5\n";
        let nodes = parse_file(raw);
        assert!(loader_never_ends(raw));
        assert!(!loader_never_ends(b"[A]\nx=1\n[B]\nz=3\n[C]\nq=4\n"));
        assert!(nodes.len() < 64, "{nodes:?}");
        assert_eq!(nodes[0], IniNode { header: b"[A]\n".to_vec(), body: vec![b"x=1\n".to_vec()] });
    }

    /// Lines before the first section, and a stray blank line, are nodes of their own: nothing
    /// belongs to them, and their bytes are written back untouched.
    #[test]
    fn lines_outside_a_section_are_kept() {
        let mut m = files("; comment\r\n\r\n[A]\r\nx=1\r\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "A", "y", "2");
        assert_eq!(text(&m), "; comment\r\n\r\n[A]\r\ny=2\r\nx=1\r\n");
        // The name of a header that has no '[' is the line without its first character: a blank
        // line "\n" is the section "" and "xab" the section "ab".
        assert_eq!(section_name(b"\n"), b"");
        assert_eq!(section_name(b"xab\n"), b"ab\n");
        assert_eq!(section_name(b"[Game Options]\n"), b"Game Options");
        assert_eq!(section_name(b"foo[Bar]baz\n"), b"Bar");
        // A ']' first: the name runs on past the NUL it became, so "]\n" is the section "\n", not "".
        assert_eq!(section_name(b"]\n"), b"\n");
        assert_eq!(section_name(b"]a[b]\n"), b"a[b]\n");
        assert_eq!(section_name(b"x]y[z]\n"), b"");
    }

    /// A line without '=' that is the key itself gets "=" and the value appended.
    #[test]
    fn the_key_is_the_text_before_the_first_equals_sign() {
        let mut m = files("[A]\r\na=b=c\r\nk\r\n");
        let mut ini = ExoIni::default();
        ini.write_entry(&mut m, F, "A", "a", "z");
        assert_eq!(text(&m), "[A]\r\na=z\r\nk\r\n");
        assert_eq!(ini.read_entry(&mut m, F, "A", "a"), Some(b"z".to_vec()));
    }

    /// : the value is everything after the first '=' (spaces kept) without the final "\n".
    #[test]
    fn the_reader_returns_the_text_after_the_first_equals_sign() {
        let mut m = files("[Game Options]\r\nDifficulty Level=2\r\nName = a=b \r\nLast=end");
        let mut ini = ExoIni::default();
        assert_eq!(ini.read_entry(&mut m, F, "Game Options", "Difficulty Level"), Some(b"2".to_vec()));
        // "Name " is not "Name": no trimming.
        assert_eq!(ini.read_entry(&mut m, F, "Game Options", "Name"), None);
        assert_eq!(ini.read_entry(&mut m, F, "Game Options", "Name "), Some(b" a=b ".to_vec()));
        // The last line has no "\n" to drop.
        assert_eq!(ini.read_entry(&mut m, F, "Game Options", "Last"), Some(b"end".to_vec()));
        assert_eq!(ini.read_entry(&mut m, F, "Game Options", "Missing"), None);
        assert_eq!(ini.read_entry(&mut m, F, "game options", "Difficulty Level"), None);
    }

    /// The list is kept between calls (the same file name, compared without case) and thrown away
    /// for another name: an edit of the file behind the cache's back is not seen.
    #[test]
    fn the_list_is_cached_by_file_name() {
        let mut m = files("[A]\r\nx=1\r\n");
        let mut ini = ExoIni::default();
        assert_eq!(ini.read_entry(&mut m, F, "A", "x"), Some(b"1".to_vec()));
        m.files.insert(F.into(), b"[A]\r\nx=2\r\n".to_vec());
        assert_eq!(ini.read_entry(&mut m, "SWKOTOR2.INI", "A", "x"), Some(b"1".to_vec()));
        m.files.insert("other.ini".into(), b"[A]\r\nx=3\r\n".to_vec());
        assert_eq!(ini.read_entry(&mut m, "other.ini", "A", "x"), Some(b"3".to_vec()));
        assert_eq!(ini.read_entry(&mut m, F, "A", "x"), Some(b"2".to_vec()));
        // A file that does not open gives nothing and leaves the list empty (the next call tries again).
        assert_eq!(ini.read_entry(&mut m, "none.ini", "A", "x"), None);
        assert!(ini.nodes.is_empty());
    }

    /// fopen "r" fails, fopen "w" makes the file: a first write creates the ini with the new
    /// section; with "w" refused the function ends and the list stays empty.
    #[test]
    fn a_missing_file_is_created_and_a_refused_one_ends_the_call() {
        let mut m = MemFiles::default();
        let mut ini = ExoIni::default();
        assert!(ini.write_entry(&mut m, F, "A", "x", "1"));
        assert_eq!(text(&m), "\r\n[A]\r\nx=1\r\n");
        let mut ro = MemFiles { read_only: vec!["ro.ini".into()], ..MemFiles::default() };
        let mut ini = ExoIni::default();
        assert!(!ini.write_entry(&mut ro, "ro.ini", "A", "x", "1"));
        assert!(ro.files.is_empty());
        // The file exists but is read only: the list changes, the write fails.
        ro.files.insert("ro.ini".into(), b"[A]\r\nx=0\r\n".to_vec());
        assert!(!ini.write_entry(&mut ro, "ro.ini", "A", "x", "1"));
        assert_eq!(ro.files["ro.ini"], b"[A]\r\nx=0\r\n");
        assert_eq!(ini.nodes[0].body[0], b"x=1\n");
    }

    #[test]
    fn long_lines_split_and_a_ctrl_z_can_lose_the_section_before_it() {
        let long = "k=".to_string() + &"v".repeat(600);
        let raw = format!("[A]\r\n{long}\r\n[B]\r\ny=1\r\n\x1a[C]\r\nz=2\r\n");
        let nodes = parse_file(raw.as_bytes());
        assert_eq!(nodes[0].body[0].len(), 511);
        assert_eq!(nodes[0].body[1].len(), 600 + 2 - 511 + 1);
        assert_eq!(nodes.len(), 1);
        // Without the Ctrl-Z the CR LF file reads as written.
        let nodes = parse_file(raw.replace('\x1a', "").as_bytes());
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[1].body, vec![b"y=1\n".to_vec()]);
    }

    /// A CR that ends the 0x1000-byte chunk before a `\n` is dropped and the `\n` left for the next
    /// read (FCRLF): the line ends once, and the seek after "[C]" still lands at its start.
    #[test]
    fn a_cr_lf_split_by_the_buffer_reads_as_one_line_end() {
        let mut raw = b"[A]\r\n".to_vec();
        raw.extend(std::iter::repeat_n(b'x', 0x1000 - raw.len() - 1));
        raw.extend_from_slice(b"\r\n[B]\r\ny=1\r\n[C]\r\nz=2\r\n");
        let nodes = parse_file(&raw);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[2], IniNode { header: b"[C]\n".to_vec(), body: vec![b"z=2\n".to_vec()] });
        assert_eq!(nodes[0].body.concat().len(), 0x1000 - 5 - 1 + 1);
        assert_eq!(nodes[1], IniNode { header: b"[B]\n".to_vec(), body: vec![b"y=1\n".to_vec()] });
    }
}
