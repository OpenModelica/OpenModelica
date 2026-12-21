// Manually written file.
//
// The `external "C"` functions of `OMCompiler/Compiler/Util/Print.mo`: two
// per-thread buffers (a normal print buffer and an error buffer), plus a
// stack of saved buffers used by templates that want to render a subtree,
// capture the text, and then roll back to the prior buffer.
//
// They are `thread_local!` `RefCell`s. The buffers are
// kept as `String` for cheap byte-level append; conversion to `ArcStr`
// happens only at the boundary functions `getString` / `getErrorString`
// which the MetaModelica callers consume.

#![allow(non_snake_case)]

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write as _;

use arcstr::ArcStr;
use metamodelica::Result;

#[derive(Default)]
struct PrintState {
    buf: String,
    err_buf: String,
    /// Saved buffers by handle, the handle being the lowest free slot.
    saved: Vec<Option<String>>,
}

thread_local! {
    static STATE: RefCell<PrintState> = RefCell::new(PrintState::default());
}

fn with<R>(f: impl FnOnce(&mut PrintState) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub fn clearBuf() {
    with(|s| s.buf.clear());
}

pub fn clearErrorBuf() {
    with(|s| s.err_buf.clear());
}

pub fn getBufLength() -> i32 {
    with(|s| s.buf.len() as i32)
}

pub fn getErrorString() -> Result<ArcStr> {
    Ok(with(|s| ArcStr::from(s.err_buf.as_str())))
}

pub fn getString() -> Result<ArcStr> {
    Ok(with(|s| ArcStr::from(s.buf.as_str())))
}

pub fn hasBufNewLineAtEnd() -> bool {
    with(|s| s.buf.ends_with('\n'))
}

pub fn printBuf(inString: ArcStr) -> Result<()> {
    with(|s| s.buf.push_str(&inString));
    Ok(())
}

/// Runs `f` on the print buffer itself; `f` must not call back into `Print`.
pub fn with_buf<R>(f: impl FnOnce(&mut String) -> R) -> R {
    with(|s| f(&mut s.buf))
}

pub fn printBufNewLine() -> Result<()> {
    with(|s| s.buf.push('\n'));
    Ok(())
}

pub fn printBufSpace(inNumOfSpaces: i32) -> Result<()> {
    if inNumOfSpaces > 0 {
        with(|s| {
            for _ in 0..inNumOfSpaces {
                s.buf.push(' ');
            }
        });
    }
    Ok(())
}

pub fn printErrorBuf(inString: ArcStr) -> Result<()> {
    with(|s| s.err_buf.push_str(&inString));
    Ok(())
}

/// Pop the saved buffer named by `handle` back into the active print
/// buffer. The saved entry is dropped, so handles are single-use.
pub fn restoreBuf(handle: i32) -> Result<()> {
    with(|s| {
        if let Some(prev) = s.saved.get_mut(handle as usize).and_then(Option::take) {
            s.buf = prev;
        }
    });
    Ok(())
}

/// Save the active print buffer under a fresh handle and return that
/// handle to the caller. The buffer is reset to empty so the caller can
/// render a subtree in isolation before calling [`restoreBuf`] to splice
/// the saved text back.
pub fn saveAndClearBuf() -> Result<i32> {
    Ok(with(|s| {
        let prev = std::mem::take(&mut s.buf);
        match s.saved.iter().position(Option::is_none) {
            Some(h) => {
                s.saved[h] = Some(prev);
                h as i32
            }
            None => {
                s.saved.push(Some(prev));
                (s.saved.len() - 1) as i32
            }
        }
    }))
}

pub fn writeBuf(filename: ArcStr) -> Result<()> {
    let contents = with(|s| s.buf.clone());
    openmodelica_wasi::fs::write(filename.as_str(), contents.as_bytes())
        .map_err(|_| "Print.writeBuf: write failed for {filename}")?;
    Ok(())
}

/// Parse one `/*#modelicaLine [file:lineStart:colStart-lineEnd:colEnd]*/`
/// marker line, returning `(file, lineStart)`. The accepted shape is
///
/// * Unix:    `^ */[*]#modelicaLine .(.*):([0-9]*):[0-9]*-[0-9]*:[0-9]*.[*]/$`
/// * Windows: `^ */[*]#modelicaLine .(.:/.*):([0-9]*):[0-9]*-[0-9]*:[0-9]*.[*]/$`
///   (drive letter included in the file group)
///
/// The location suffix is matched from the right, so the file may itself
/// contain colons (e.g. a Linux directory named `model:variant`). The digit
/// runs may be empty (strtol of "" yields 0) and the line must end
/// immediately after the closing `*/`.
fn parse_modelica_line_marker(line: &str) -> Option<(&str, u64)> {
    fn rsplit_digits(s: &str, sep: char) -> Option<(&str, &str)> {
        let (head, digits) = s.rsplit_once(sep)?;
        digits.bytes().all(|b| b.is_ascii_digit()).then_some((head, digits))
    }
    let s = line.trim_start_matches(' ');
    let s = s.strip_prefix("/*#modelicaLine ")?;
    // `.` before the group: the `[` bracket (any single byte in the regex).
    let s = s.get(1..)?;
    // `.` for the `]` bracket, then the closing `*/` and end of line.
    let s = s.strip_suffix("*/")?;
    let s = &s[..s.char_indices().next_back()?.0];
    let (s, _) = rsplit_digits(s, ':')?;
    let (s, _) = rsplit_digits(s, '-')?;
    let (s, _) = rsplit_digits(s, ':')?;
    let (file, line_digits) = rsplit_digits(s, ':')?;
    let line_no = line_digits.parse::<u64>().unwrap_or(0); // strtol("") == 0
    // File group on Windows: one char, then ":/" (the drive prefix).
    if cfg!(windows) {
        let drive_end = file.char_indices().nth(1).map(|(i, _)| i)?;
        if !file[drive_end..].starts_with(":/") {
            return None;
        }
    }
    Some((file, line_no))
}

/// `^ */[*]#endModelicaLine[*]/$`
fn is_end_modelica_line_marker(line: &str) -> bool {
    line.trim_start_matches(' ') == "/*#endModelicaLine*/"
}

/// Same as [`writeBuf`] but converts the `/*#modelicaLine [...]*/` /
/// `/*#endModelicaLine*/` markers that the code generators emit under
/// `-d=gendebugsymbols` into C `#line` preprocessor directives, so that
/// `__FILE__`/`__LINE__` (and debugger stepping) inside the generated code
/// refer to the originating Modelica source:
///
/// * a 5-line preamble defines `OMC_FILE` as the generated file's own name
///   (overridable via `OMC_BASE_FILE`);
/// * a begin marker records (file, line) and is itself dropped;
/// * every line inside a marker region is prefixed with
///   `#line <line> "<file>"`;
/// * the end marker becomes `#line <n> OMC_FILE`, switching the location
///   back to the generated file (`n` is the line counter, which starts at 6
///   after the 5-line preamble);
/// * with `OPENMODELICA_BACKEND_STUBS` set, only the basename of the
///   generated file is used in the preamble.
///
/// An empty buffer still creates/truncates the file but reports failure.
pub fn writeBufConvertLines(filename: ArcStr) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(filename.as_str())
        .map_err(|_| "Print.writeBufConvertLines: cannot open {filename}")?;
    // The print buffer is cleared on every path but the one where the file
    // cannot be opened (the `?` above).
    let contents = with(|s| std::mem::take(&mut s.buf));
    if contents.is_empty() {
        // Nothing to write: close the file and report failure.
        return Err("Print.writeBufConvertLines: nothing to write to {filename}");
    }

    let mut out = String::with_capacity(contents.len() + contents.len() / 8);
    // On Windows the C opens the file in text mode ("wt"), so backslashes in
    // the name are normalised to keep #line paths compileable.
    let own_name = if cfg!(windows) {
        filename.replace('\\', "/")
    } else {
        filename.to_string()
    };
    let own_name = if std::env::var_os("OPENMODELICA_BACKEND_STUBS").is_some() {
        std::path::Path::new(&own_name)
            .file_name()
            .map(|b| b.to_string_lossy().into_owned())
            .unwrap_or(own_name)
    } else {
        own_name
    };
    out.push_str(&format!(
        "#ifdef OMC_BASE_FILE\n  #define OMC_FILE OMC_BASE_FILE\n#else\n  #define OMC_FILE \"{own_name}\"\n#endif\n"
    ));

    // Number of the next physical output line, 1-based; the preamble above
    // is 5 lines, so the first content line is line 6.
    let mut nlines: u64 = 6;
    let mut region: Option<(String, u64)> = None;
    let mut rest = contents.as_str();
    loop {
        let Some(nl) = rest.find('\n') else {
            // Final fragment without a trailing newline: emitted verbatim.
            out.push_str(rest);
            break;
        };
        let (line, tail) = rest.split_at(nl);
        rest = &tail[1..];
        if let Some((file, line_no)) = parse_modelica_line_marker(line) {
            let file = if cfg!(windows) {
                file.replace('\\', "/")
            } else {
                file.to_string()
            };
            region = Some((file, line_no));
        } else if is_end_modelica_line_marker(line) {
            // Sometimes there is an #endModelicaLine without a matching
            // begin marker; those are dropped without a directive.
            if region.take().is_some() {
                out.push_str(&format!("#line {nlines} OMC_FILE\n"));
                nlines += 1;
            }
        } else if let Some((file, line_no)) = &region {
            out.push_str(&format!("#line {line_no} \"{file}\"\n"));
            out.push_str(line);
            out.push('\n');
            nlines += 2;
        } else {
            out.push_str(line);
            out.push('\n');
            nlines += 1;
        }
    }

    f.write_all(out.as_bytes())
        .map_err(|_| "Print.writeBufConvertLines: write failed for {filename}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_modelica_line_marker as parse;

    #[cfg(not(windows))]
    #[test]
    fn modelica_line_marker_unix_paths() {
        assert_eq!(
            parse("  /*#modelicaLine [/work/model_variant/TraceCoverage.mo:7:5-11:11]*/"),
            Some(("/work/model_variant/TraceCoverage.mo", 7))
        );
        // A colon in a directory name used to truncate the file at that colon
        // and drop the marker.
        assert_eq!(
            parse("/*#modelicaLine [/work/model:variant/TraceCoverage.mo:7:5-11:11]*/"),
            Some(("/work/model:variant/TraceCoverage.mo", 7))
        );
        assert_eq!(parse("/*#modelicaLine [a:b:c.mo:12:1-12:30]*/"), Some(("a:b:c.mo", 12)));
        // Empty digit runs read as 0, like strtol("").
        assert_eq!(parse("/*#modelicaLine [f.mo::-:]*/"), Some(("f.mo", 0)));
    }

    #[cfg(windows)]
    #[test]
    fn modelica_line_marker_windows_paths() {
        assert_eq!(
            parse("/*#modelicaLine [C:/work/model_variant/M.mo:7:5-11:11]*/"),
            Some(("C:/work/model_variant/M.mo", 7))
        );
        assert_eq!(parse("/*#modelicaLine [/work/M.mo:7:5-11:11]*/"), None);
    }

    #[test]
    fn modelica_line_marker_rejects_malformed() {
        for line in [
            "/*#endModelicaLine*/",
            "/*#modelicaLine [f.mo:7:5-11:11]*/ trailing",
            "/*#modelicaLine [f.mo:7:5:11:11]*/",
            "/*#modelicaLine [f.mo:7x:5-11:11]*/",
            "/*#modelicaLine [f.mo]*/",
            "/*#modelicaLine */",
            "// /*#modelicaLine [f.mo:7:5-11:11]*/",
        ] {
            assert_eq!(parse(line), None, "{line}");
        }
    }
}
