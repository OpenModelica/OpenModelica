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
    fn split_digits(s: &str) -> (&str, &str) {
        let end = s.bytes().take_while(u8::is_ascii_digit).count();
        s.split_at(end)
    }
    let s = line.trim_start_matches(' ');
    let s = s.strip_prefix("/*#modelicaLine ")?;
    let s = s.get(1..)?;
    let (file, s) = if cfg!(windows) {
        let drive_end = s.char_indices().nth(1).map(|(i, _)| i)?;
        let rest = s.get(drive_end..)?;
        if !rest.starts_with(":/") {
            return None;
        }
        let after_colon = drive_end + 1;
        let path_len = s[after_colon..].find(':')?;
        s.split_at(after_colon + path_len)
    } else {
        let path_len = s.find(':')?;
        s.split_at(path_len)
    };
    let s = s.strip_prefix(':')?;
    let (line_digits, s) = split_digits(s);
    let line_no = line_digits.parse::<u64>().unwrap_or(0);
    let s = s.strip_prefix(':')?;
    let (_, s) = split_digits(s);
    let s = s.strip_prefix('-')?;
    let (_, s) = split_digits(s);
    let s = s.strip_prefix(':')?;
    let (_, s) = split_digits(s);
    let mut chars = s.chars();
    chars.next()?;
    if chars.as_str() != "*/" {
        return None;
    }
    Some((file, line_no))
}

fn is_end_marker(line: &str) -> bool {
    line.trim_start_matches(' ') == "/*#endModelicaLine*/"
}
