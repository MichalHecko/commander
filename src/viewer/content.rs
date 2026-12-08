//! What the viewer shows, without any UI: memory-mapped bytes, encoding detection, lines decoded on demand.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use gpui::SharedString;
use memmap2::Mmap;
use std::{fs::File, io, path::Path};

const SMALL: u64 = 2 << 20; // decode + highlight up front below this; above it lines are decoded on demand
const MAX_COLS: usize = 2000;

enum Data {
    Map(Mmap),
    Mem(Vec<u8>),
}

impl Data {
    fn bytes(&self) -> &[u8] {
        match self {
            Data::Map(m) => m,
            Data::Mem(v) => v,
        }
    }
}

pub struct Content {
    data: Data,
    enc: &'static Encoding,
    lines: Vec<usize>,
    /// Index of the longest line: the list takes its width from it instead of measuring every line.
    pub longest: usize,
    small: Option<Vec<SharedString>>,
    pub binary: bool,
}

/// Blocking: run in the background.
pub fn load(path: &Path) -> io::Result<Content> {
    let f = File::open(path)?;
    let len = f.metadata()?.len();
    // SAFETY: read-only map; if another process truncates the file we may read zeros, never UB in safe code paths we use.
    let data = if len == 0 { Data::Mem(Vec::new()) } else { Data::Map(unsafe { Mmap::map(&f)? }) };
    let head = &data.bytes()[..(len as usize).min(64 << 10)];
    let (enc, bom) = Encoding::for_bom(head).unwrap_or_else(|| {
        let mut d = chardetng::EncodingDetector::new();
        d.feed(head, head.len() as u64 == len);
        (d.guess(None, true), 0)
    });
    let binary = bom == 0 && head.contains(&0);
    // UTF-16 can't be split on '\n' bytes: decode it to UTF-8 up front.
    let (data, enc, bom) = if !binary && (enc == UTF_16LE || enc == UTF_16BE) {
        let s = enc.decode(data.bytes()).0.into_owned();
        (Data::Mem(s.into_bytes()), UTF_8, 0)
    } else {
        (data, enc, bom)
    };
    let bytes = data.bytes();
    let mut lines = vec![bom];
    lines.extend(bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1));
    if lines.len() > 1 && lines.last() == Some(&bytes.len()) {
        lines.pop();
    }
    let longest = (0..lines.len())
        .max_by_key(|&i| lines.get(i + 1).unwrap_or(&bytes.len()) - lines[i])
        .unwrap_or(0);
    let mut c = Content { data, enc, lines, longest, small: None, binary };
    if !binary && len <= SMALL {
        c.small = Some((0..c.lines.len()).map(|i| c.decode(i).into()).collect());
    }
    Ok(c)
}

impl Content {
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn len(&self) -> usize {
        self.data.bytes().len()
    }

    pub fn encoding(&self) -> &'static str {
        self.enc.name()
    }

    /// Every line, decoded up front: only for files small enough to highlight.
    pub fn small_lines(&self) -> Option<&[SharedString]> {
        self.small.as_deref()
    }

    fn decode(&self, i: usize) -> String {
        let b = self.data.bytes();
        let end = self.lines.get(i + 1).copied().unwrap_or(b.len());
        let mut raw = &b[self.lines[i]..end];
        while let [rest @ .., b'\n' | b'\r'] = raw {
            raw = rest;
        }
        let s = self.enc.decode_without_bom_handling(raw).0;
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            if out.len() >= MAX_COLS {
                out.push('…'); // ponytail: very long lines are cut, a minified 1 MB line would stall text shaping
                break;
            }
            if ch == '\t' {
                out.push_str("    ");
            } else {
                out.push(ch);
            }
        }
        out
    }

    pub fn line(&self, i: usize) -> SharedString {
        match &self.small {
            Some(v) => v[i].clone(),
            None => self.decode(i).into(),
        }
    }

    pub fn hex_row(&self, r: usize) -> String {
        let b = self.data.bytes();
        let chunk = &b[r * 16..(r * 16 + 16).min(b.len())];
        let mut s = format!("{:08x}  ", r * 16);
        for i in 0..16 {
            match chunk.get(i) {
                Some(x) => s.push_str(&format!("{x:02x} ")),
                None => s.push_str("   "),
            }
            if i == 7 {
                s.push(' ');
            }
        }
        s.push(' ');
        s.extend(chunk.iter().map(|&x| if x.is_ascii_graphic() || x == b' ' { x as char } else { '.' }));
        s
    }
}
