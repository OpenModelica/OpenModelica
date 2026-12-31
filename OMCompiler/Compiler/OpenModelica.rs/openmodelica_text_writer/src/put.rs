//! The macros for template text and the values they write.

use crate::{TextWriter, push_int};
use arcstr::ArcStr;
use metamodelica::Result;
use std::borrow::Cow;

/// A value in `wr!` and `cat!`.
pub trait Put {
    fn put_to(&self, w: &mut TextWriter);
    fn push_to(&self, s: &mut String);
}

macro_rules! put_str {
    ($($t:ty),*) => {$(
        impl Put for $t {
            #[inline]
            fn put_to(&self, w: &mut TextWriter) {
                w.s(self)
            }
            #[inline]
            fn push_to(&self, s: &mut String) {
                s.push_str(self)
            }
        }
    )*};
}
put_str!(str, String, ArcStr, Cow<'_, str>);

macro_rules! put_int {
    ($($t:ty),*) => {$(
        impl Put for $t {
            fn put_to(&self, w: &mut TextWriter) {
                w.int(*self as i64)
            }
            fn push_to(&self, s: &mut String) {
                push_int(s, *self as i64)
            }
        }
    )*};
}
put_int!(i32, u32, i64, usize);

impl Put for bool {
    fn put_to(&self, w: &mut TextWriter) {
        w.bool(*self)
    }
    fn push_to(&self, s: &mut String) {
        s.push_str(if *self { "true" } else { "false" })
    }
}

/// A `buffer`.
impl Put for TextWriter {
    fn put_to(&self, w: &mut TextWriter) {
        w.put(self)
    }
    fn push_to(&self, s: &mut String) {
        s.push_str(&self.out)
    }
}

impl<T: Put + ?Sized> Put for &T {
    #[inline]
    fn put_to(&self, w: &mut TextWriter) {
        (**self).put_to(w)
    }
    #[inline]
    fn push_to(&self, s: &mut String) {
        (**self).push_to(s)
    }
}

pub struct Nl;
/// A new line. It does not indent an empty line, as "\n" in a literal does.
pub const NL: Nl = Nl;

impl Put for Nl {
    fn put_to(&self, w: &mut TextWriter) {
        w.nl()
    }
    fn push_to(&self, s: &mut String) {
        s.push('\n')
    }
}

pub struct SoftNl;
/// A new line if there is text on this line.
pub const SNL: SoftNl = SoftNl;

impl Put for SoftNl {
    fn put_to(&self, w: &mut TextWriter) {
        w.soft_nl()
    }
    fn push_to(&self, s: &mut String) {
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n')
        }
    }
}

pub fn istr(v: impl Put) -> String {
    let mut s = String::new();
    v.push_to(&mut s);
    s
}

/// The items separated by `sep`, without the empty ones.
pub fn join<T, R: AsRef<str>>(
    items: impl IntoIterator<Item = T>,
    sep: &str,
    mut f: impl FnMut(T) -> Result<R>,
) -> Result<String> {
    let mut s = String::new();
    for item in items {
        let r = f(item)?;
        let r = r.as_ref();
        if !r.is_empty() {
            if !s.is_empty() {
                s.push_str(sep);
            }
            s.push_str(r);
        }
    }
    Ok(s)
}

/// Writes template text into a `TextWriter`. The items are adjacent string
/// literals, values, `@f(args)` for `f(w, args)?`, `in n { .. }` for text that
/// is indented by n, and `when (condition) { .. }`.
#[macro_export]
macro_rules! wr {
    ($w:expr;) => {};
    ($w:expr; in $n:literal { $($b:tt)* } $(, $($rest:tt)*)?) => {{
        $w.try_indent($n, |w| {
            $crate::wr!(w; $($b)*);
            Ok(())
        })?;
        $crate::wr!($w; $($($rest)*)?);
    }};
    ($w:expr; when ($c:expr) { $($b:tt)* } $(, $($rest:tt)*)?) => {{
        if $c {
            $crate::wr!($w; $($b)*);
        }
        $crate::wr!($w; $($($rest)*)?);
    }};
    ($w:expr; @ $($f:ident)::+ ($($a:tt)*) $(, $($rest:tt)*)?) => {{
        $($f)::+($w.me(), $($a)*)?;
        $crate::wr!($w; $($($rest)*)?);
    }};
    ($w:expr; concat!($($c:tt)*) $(, $($rest:tt)*)?) => {{
        $w.lit(concat!($($c)*));
        $crate::wr!($w; $($($rest)*)?);
    }};
    ($w:expr; $($l:literal)+ $(, $($rest:tt)*)?) => {{
        if const { $crate::is_word(concat!($($l),+)) } {
            $w.word(concat!($($l),+));
        } else {
            $w.lit(concat!($($l),+));
        }
        $crate::wr!($w; $($($rest)*)?);
    }};
    ($w:expr; $e:expr $(, $($rest:tt)*)?) => {{
        $crate::Put::put_to(&$e, $w.me());
        $crate::wr!($w; $($($rest)*)?);
    }};
}

/// A `buffer` with the text of `wr!`.
#[macro_export]
macro_rules! txt {
    ($($t:tt)*) => {{
        let mut w = $crate::TextWriter::buffer();
        $crate::wr!(w; $($t)*);
        w
    }};
}

/// A String of adjacent string literals and values.
#[macro_export]
macro_rules! cat {
    (@$s:ident) => {};
    (@$s:ident $($l:literal)+ $(, $($rest:tt)*)?) => {{
        $s.push_str(concat!($($l),+));
        $crate::cat!(@$s $($($rest)*)?);
    }};
    (@$s:ident $e:expr $(, $($rest:tt)*)?) => {{
        $crate::Put::push_to(&$e, &mut $s);
        $crate::cat!(@$s $($($rest)*)?);
    }};
    ($($t:tt)*) => {{
        let mut s = String::with_capacity(64);
        $crate::cat!(@s $($t)*);
        s
    }};
}
