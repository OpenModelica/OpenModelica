//! `diffModelicaFileListings`: puts the changes that the scripting API made to
//! a class into the text the user wrote, keeping the user's formatting.
//!
//! The API lists the edited class with omc's printer (`after`), which formats
//! everything its own way. So the user's text (`before`) is printed too
//! (`before_canonical`, unparse(parse(before))): it has the same tokens as
//! `before`, and since it comes from the same printer as `after`, the
//! difference of the two is the edit only. That difference is applied to
//! `before`:
//!
//! - Text that did not change is copied from `before`. Comments are not
//!   compared, so a comment that the AST moved or lost stays where it was.
//! - New code has the layout of `after`, indented like its neighbours; a list
//!   with an element on each line gets new elements on lines of their own.
//! - Code that moved keeps its text. In the classes the edit changes, code
//!   that the printer moved follows it.
//! - Deleted code takes the comments on its lines and those directly above
//!   it, but not a comment between two elements, which can belong to either.
//!
//! The texts have LF line endings and no byte order mark; omc handles those.

mod lex;
mod merge;
mod myers;

pub use merge::Stats;

/// The output of [`render`].
/// `ModelicaDiff.Format` in omc.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Format {
    /// The merged text.
    Plain,
    /// Terminal escape sequences: added text underlined green, deleted text struck red.
    Color,
    /// `<equal>`, `<add>` and `<del>` elements.
    Xml,
}

/// `before` with the changes from `before_canonical` to `after`.
/// `before_canonical` is omc's listing of `before` (unparse(parse(before))).
// TODO: Take omc's parser and printer as a function instead of
// `before_canonical`, list `before` only when it is needed, and move the
// sanity check of omc here (return None when it fails).
pub fn merge(before: &str, before_canonical: &str, after: &str) -> String {
    merge::merge(before, before_canonical, after).0
}

/// [`merge`] with what it did.
pub fn merge_with_stats(before: &str, before_canonical: &str, after: &str) -> (String, Stats) {
    merge::merge(before, before_canonical, after)
}

/// `merged` as `format`: itself, or a diff of `before` and it.
pub fn render(before: &str, merged: &str, format: Format) -> String {
    merge::render(before, merged, format)
}

/// Whether `a` and `b` have the same code, ignoring whitespace, comments, the
/// common indentation of the lines of multi-line strings and a leading
/// `within` clause.
pub fn code_equal(a: &str, b: &str) -> bool {
    merge::code_equal(a, b)
}
