//! Writes the generated files.

use arcstr::ArcStr;
use metamodelica::Result;
use openmodelica_util::{Flags, System, Testsuite};
use std::fmt::Write as _;

/// Writes a file, which the testsuite removes after the test.
pub fn write_file(path: &str, text: impl AsRef<str>) -> Result<()> {
    openmodelica_wasi::fs::write(path, text.as_ref().as_bytes()).map_err(|_| "cannot write a generated file")?;
    if Testsuite::isRunning()? {
        System::appendFile(Testsuite::getTempFilesFile()?, arcstr::format!("{path}\n"))?;
    }
    Ok(())
}

/// Writes a C file. With -d=gendebugsymbols the markers of the Modelica lines
/// become `#line` directives.
pub fn write_c_file(path: &str, text: &str) -> Result<()> {
    if text.is_empty() || !Flags::isSet(Flags::GEN_DEBUG_SYMBOLS.clone())? {
        return write_file(path, text);
    }
    // realpath needs an existing file
    write_file(path, "")?;
    let name = System::realpath(ArcStr::from(path))?;
    openmodelica_wasi::fs::write(path, convert_lines(text, &name).as_bytes())
        .map_err(|_| "cannot write a generated file")
}

/// Defines `OMC_FILE` as the file's own name, and puts `#line` before each line
/// between the markers `/*#modelicaLine [...]*/` and `/*#endModelicaLine*/`.
pub(crate) fn convert_lines(text: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let name = if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.to_string()
    };
    let name = if std::env::var_os("OPENMODELICA_BACKEND_STUBS").is_some() {
        name.rsplit('/').next().unwrap_or(&name)
    } else {
        &name
    };
    let _ = write!(
        out,
        "#ifdef OMC_BASE_FILE\n  #define OMC_FILE OMC_BASE_FILE\n#else\n  #define OMC_FILE \"{name}\"\n#endif\n"
    );
    // The number of the next line, after the 5 lines above.
    let mut line_no: u64 = 6;
    let mut region: Option<(String, u64)> = None;
    let mut rest = text;
    while let Some(nl) = rest.find('\n') {
        let line = &rest[..nl];
        rest = &rest[nl + 1..];
        if let Some((file, n)) = modelica_line_marker(line) {
            region = Some((
                if cfg!(windows) {
                    file.replace('\\', "/")
                } else {
                    file.to_string()
                },
                n,
            ));
        } else if is_end_marker(line) {
            if region.take().is_some() {
                let _ = writeln!(out, "#line {line_no} OMC_FILE");
                line_no += 1;
            }
        } else {
            if let Some((file, n)) = &region {
                let _ = writeln!(out, "#line {n} \"{file}\"");
                line_no += 1;
            }
            out.push_str(line);
            out.push('\n');
            line_no += 1;
        }
    }
    out.push_str(rest);
    out
}

/// Parse one `/*#modelicaLine [file:lineStart:colStart-lineEnd:colEnd]*/`
/// marker line, returning `(file, lineStart)`. The file has a
/// drive letter on Windows. The numbers may be empty.
fn modelica_line_marker(line: &str) -> Option<(&str, u64)> {
    fn rsplit_digits(s: &str, sep: char) -> Option<(&str, &str)> {
        let (head, digits) = s.rsplit_once(sep)?;
        digits.bytes().all(|b| b.is_ascii_digit()).then_some((head, digits))
    }
    let s = line.trim_start_matches(' ');
    let s = s.strip_prefix("/*#modelicaLine ")?;
    let s = s.get(1..)?;
    let s = s.strip_suffix("*/")?;
    let s = &s[..s.char_indices().next_back()?.0];
    // The location suffix is matched from the right so that the file
    // may itself contain colons.
    let (s, _) = rsplit_digits(s, ':')?;
    let (s, _) = rsplit_digits(s, '-')?;
    let (s, _) = rsplit_digits(s, ':')?;
    let (file, line_digits) = rsplit_digits(s, ':')?;
    let line_no = line_digits.parse::<u64>().unwrap_or(0);
    if cfg!(windows) {
        let drive_end = file.char_indices().nth(1).map(|(i, _)| i)?;
        if !file[drive_end..].starts_with(":/") {
            return None;
        }
    }
    Some((file, line_no))
}

fn is_end_marker(line: &str) -> bool {
    line.trim_start_matches(' ') == "/*#endModelicaLine*/"
}
