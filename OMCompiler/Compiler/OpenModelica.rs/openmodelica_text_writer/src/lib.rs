//! Writes the text of generated files into Strings.
//!
//! `TextWriter` keeps the layout: the indentation is written before the first
//! text of a line, `soft_nl` does nothing at the start of a text, and an
//! iteration leaves out the items that write nothing. The macro `wr!` writes
//! the template text, `cat!` makes a String of one line.

use metamodelica::Result;

mod file;
mod put;
#[cfg(test)]
mod tests;
pub use file::{write_c_file, write_file};
pub use put::{NL, Put, SNL, istr, join};

#[derive(Default)]
pub struct TextWriter {
    pub out: String,
    ind: usize,
    in_line: bool,
    /// The number of texts written, to tell an empty text from nothing.
    count: usize,
    /// `count` at the start of the current text.
    mark: usize,
    buffer: bool,
    /// For a `buffer`: the empty lines that `put` indents all the same.
    blank: Vec<usize>,
}

/// A position to go back to with `restore`.
#[derive(Clone, Copy)]
pub struct Saved {
    len: usize,
    in_line: bool,
    count: usize,
}

/// A `buffer` with the text that `f` writes.
pub fn text(f: impl FnOnce(&mut TextWriter) -> Result<()>) -> Result<TextWriter> {
    let mut w = TextWriter::buffer();
    f(&mut w)?;
    Ok(w)
}

impl TextWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(n: usize) -> Self {
        Self {
            out: String::with_capacity(n),
            ..Self::default()
        }
    }

    /// A text that is written later with `put`: its lines get the indentation
    /// of the place where it is written.
    pub fn buffer() -> Self {
        Self {
            buffer: true,
            ..Self::default()
        }
    }

    /// Writes a `buffer`.
    pub fn put(&mut self, b: &TextWriter) {
        if b.count == 0 {
            return;
        }
        let s = b.out.as_str();
        if b.blank.is_empty() && !s.as_bytes().contains(&b'\n') {
            self.enter();
            self.out.push_str(s);
            return;
        }
        self.out.reserve(s.len());
        let mut blank = b.blank.iter().copied().peekable();
        let mut pos = 0;
        loop {
            while blank.next_if(|&p| p < pos).is_some() {}
            let end = s[pos..].find('\n').map(|i| pos + i);
            let line_end = end.unwrap_or(s.len());
            if line_end > pos {
                self.enter();
                self.out.push_str(&s[pos..line_end]);
            } else if blank.peek() == Some(&pos) {
                self.begin();
            }
            match end {
                Some(e) => {
                    self.nl();
                    pos = e + 1;
                }
                None => break,
            }
        }
    }

    /// The text of a `buffer` alone, as it would be written at column 0.
    pub fn into_string(self) -> String {
        self.out
    }

    pub fn str(&self) -> &str {
        &self.out
    }

    /// `self` as a reference, also for a variable that is one (`wr!`).
    #[inline]
    pub fn me(&mut self) -> &mut Self {
        self
    }

    /// A writer for a text that is written later with `append`, at the
    /// indentation of `self` and at the start of a line if `start`.
    pub fn sub(&self, start: bool) -> Self {
        Self {
            ind: self.ind,
            in_line: !start,
            ..Self::default()
        }
    }

    pub fn append(&mut self, sub: &TextWriter) {
        if !sub.out.is_empty() {
            self.out.push_str(&sub.out);
            self.in_line = sub.in_line;
            self.count += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn save(&self) -> Saved {
        Saved {
            len: self.out.len(),
            in_line: self.in_line,
            count: self.count,
        }
    }

    /// Drops the text written after `save`.
    pub fn restore(&mut self, s: Saved) {
        self.out.truncate(s.len);
        self.in_line = s.in_line;
        self.count = s.count;
        while self
            .blank
            .last()
            .is_some_and(|&p| p > s.len || p == s.len && !s.in_line)
        {
            self.blank.pop();
        }
    }

    /// Writes the indentation if a line starts here. Without text after it, it
    /// is an empty text that counts.
    pub fn begin(&mut self) {
        if !self.in_line {
            self.blank_line();
        }
        self.enter();
    }

    #[inline]
    fn enter(&mut self) {
        self.count += 1;
        if !self.in_line {
            self.line_start();
            self.in_line = true;
        }
    }

    fn line_start(&mut self) {
        if self.out.capacity() == 0 {
            self.out.reserve(256);
        }
        if self.ind > 0 {
            self.spaces(self.ind);
        }
    }

    fn spaces(&mut self, mut n: usize) {
        const SPACES: &str = "                                ";
        while n > SPACES.len() {
            self.out.push_str(SPACES);
            n -= SPACES.len();
        }
        self.out.push_str(&SPACES[..n]);
    }

    fn blank_line(&mut self) {
        if self.buffer && self.ind == 0 {
            self.blank.push(self.out.len());
        }
    }

    /// Template text without a new line.
    #[inline]
    pub fn word(&mut self, s: &str) {
        self.enter();
        self.out.push_str(s);
    }

    /// Template text. Each line is indented, also an empty one.
    pub fn lit(&mut self, s: &str) {
        let mut rest = s;
        while let Some(p) = rest.find('\n') {
            if !self.in_line {
                if p == 0 {
                    self.blank_line();
                }
                self.line_start();
            }
            self.out.push_str(&rest[..=p]);
            self.in_line = false;
            self.count += 1;
            rest = &rest[p + 1..];
        }
        if !rest.is_empty() {
            self.enter();
            self.out.push_str(rest);
        }
    }

    /// A value: the lines are indented, the empty lines are not.
    pub fn s(&mut self, s: &str) {
        if !s.as_bytes().contains(&b'\n') {
            if !s.is_empty() {
                self.enter();
                self.out.push_str(s);
            }
            return;
        }
        let mut rest = s;
        while let Some(p) = rest.find('\n') {
            let line = rest[..p].strip_suffix('\r').unwrap_or(&rest[..p]);
            if !line.is_empty() {
                self.enter();
                self.out.push_str(line);
            }
            self.nl();
            rest = &rest[p + 1..];
        }
        if !rest.is_empty() {
            self.enter();
            self.out.push_str(rest);
        }
    }

    pub fn int(&mut self, i: impl Into<i64>) {
        self.enter();
        push_int(&mut self.out, i.into());
    }

    pub fn real(&mut self, r: metamodelica::Real) {
        self.enter();
        self.out.push_str(&metamodelica::realString(r));
    }

    pub fn bool(&mut self, b: bool) {
        self.enter();
        self.out.push_str(if b { "true" } else { "false" });
    }

    /// Util.escapeModelicaStringToXmlString.
    pub fn xml(&mut self, s: &str) {
        if !s.is_empty() {
            self.enter();
            push_xml(&mut self.out, s);
        }
    }

    pub fn nl(&mut self) {
        self.out.push('\n');
        self.in_line = false;
        self.count += 1;
    }

    pub fn soft_nl(&mut self) {
        if self.in_line && self.count > self.mark {
            self.nl();
        }
    }

    /// A text of its own: `soft_nl` does nothing before its first text.
    pub fn text<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let mark = std::mem::replace(&mut self.mark, self.count);
        let r = f(self);
        self.mark = mark;
        r
    }

    /// A text indented by `n`. In the middle of a line, `n` spaces are
    /// written before it if it is not empty.
    pub fn indent<R>(&mut self, n: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let pos = self.out.len();
        if self.in_line {
            self.spaces(n);
        }
        let count = self.count;
        self.ind += n;
        let r = self.text(f);
        self.ind -= n;
        if self.count == count {
            self.out.truncate(pos);
        }
        r
    }

    pub fn try_indent(&mut self, n: usize, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.indent(n, f)
    }

    /// An iteration with a separator, "\n" for a new line.
    pub fn iter<T>(&mut self, items: impl IntoIterator<Item = T>, sep: &str, mut f: impl FnMut(&mut Self, T)) {
        let _ = self.try_iter(items, sep, |w, item| {
            f(w, item);
            Ok(())
        });
    }

    pub fn lines<T>(&mut self, items: impl IntoIterator<Item = T>, f: impl FnMut(&mut Self, T)) {
        self.iter(items, "\n", f);
    }

    pub fn try_iter<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: &str,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        self.iter_sep(items, |_| Some(sep), |w, _, item| f(w, item))
    }

    pub fn try_lines<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        self.try_iter(items, "\n", f)
    }

    /// An iteration that numbers the items that write something from `first`.
    pub fn try_iter_idx<'s, T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        first: i32,
        sep: impl Into<Option<&'s str>>,
        mut f: impl FnMut(&mut Self, i32, T) -> Result<()>,
    ) -> Result<()> {
        let sep = sep.into();
        self.iter_sep(items, |_| sep, |w, i, item| f(w, first + i as i32, item))
    }

    /// An iteration where each `align`th separator is `align_sep`.
    pub fn try_iter_align<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: &str,
        align: usize,
        align_sep: &str,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        let sep = |kept: usize| Some(if align > 0 && kept % align == 0 { align_sep } else { sep });
        self.iter_sep(items, sep, |w, _, item| f(w, item))
    }

    /// An iteration that keeps the items that write nothing, as an empty text
    /// after the separator.
    pub fn try_iter_empty<'s, T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: impl Into<Option<&'s str>>,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        let sep = sep.into();
        self.iter_sep(
            items,
            |_| sep,
            |w, _, item| {
                let count = w.count;
                f(w, item)?;
                if w.count == count {
                    w.begin();
                }
                Ok(())
            },
        )
    }

    fn iter_sep<'s, T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: impl Fn(usize) -> Option<&'s str>,
        mut f: impl FnMut(&mut Self, usize, T) -> Result<()>,
    ) -> Result<()> {
        let mark = self.mark;
        let mut kept = 0;
        for item in items {
            let saved = self.save();
            if kept > 0 {
                match sep(kept) {
                    None => {}
                    Some("\n") => self.nl(),
                    Some("") => self.begin(),
                    Some(s) => self.lit(s),
                }
            }
            self.mark = self.count;
            let res = f(self, kept, item);
            if self.count == self.mark {
                self.restore(saved);
            } else {
                kept += 1;
            }
            if res.is_err() {
                self.mark = mark;
                return res;
            }
        }
        self.mark = mark;
        Ok(())
    }
}

/// Whether template text is a `word`.
pub const fn is_word(s: &str) -> bool {
    let s = s.as_bytes();
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\n' {
            return false;
        }
        i += 1;
    }
    !s.is_empty()
}

/// Util.escapeModelicaStringToXmlString.
pub fn push_xml(out: &mut String, s: &str) {
    let mut start = 0;
    for (i, b) in s.bytes().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'"' => "&quot;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'\n' => "&#10;",
            b'\r' => "&#13;",
            _ => continue,
        };
        out.push_str(&s[start..i]);
        out.push_str(entity);
        start = i + 1;
    }
    out.push_str(&s[start..]);
}

pub fn push_int(out: &mut String, i: i64) {
    let mut buf = [0u8; 20];
    let mut n = buf.len();
    let mut u = i.unsigned_abs();
    loop {
        n -= 1;
        buf[n] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if i < 0 {
        n -= 1;
        buf[n] = b'-';
    }
    out.push_str(std::str::from_utf8(&buf[n..]).unwrap());
}
