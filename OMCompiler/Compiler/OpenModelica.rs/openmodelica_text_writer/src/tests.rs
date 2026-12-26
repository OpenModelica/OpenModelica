use crate::file::convert_lines;
use crate::{NL, SNL, TextWriter, cat, txt, wr};
use metamodelica::Result;

fn written(f: impl FnOnce(&mut TextWriter) -> Result<()>) -> String {
    let mut w = TextWriter::new();
    f(&mut w).unwrap();
    w.out
}

#[test]
fn lines_are_indented() {
    let s = written(|w| {
        wr!(w; "{\n", in 2 { "a = ", 1, ";\n" "\n" "b;\n", "x\n\ny", NL }, "}");
        Ok(())
    });
    // An empty line is indented in template text, but not in a value.
    assert_eq!(s, "{\n  a = 1;\n  \n  b;\n  x\n  \n  y\n}");
    let value = "x\n\ny".to_string();
    let s = written(|w| {
        wr!(w; in 2 { &value, SNL });
        Ok(())
    });
    assert_eq!(s, "  x\n\n  y\n");
}

#[test]
fn soft_new_line_needs_text() {
    let s = written(|w| {
        wr!(w; SNL, "a", SNL, SNL, "b\n", SNL, "c");
        Ok(())
    });
    assert_eq!(s, "a\nb\nc");
}

#[test]
fn iterations_leave_out_empty_items() {
    let s = written(|w| {
        w.try_iter_idx(["a", "", "b"], 1, ",\n", |w, i, x| {
            if !x.is_empty() {
                wr!(w; x, i);
            }
            Ok(())
        })
    });
    assert_eq!(s, "a1,\nb2");
}

#[test]
fn buffers_get_the_indentation_of_their_place() {
    let body = txt!("a;\n" "\n" "b;");
    let empty = TextWriter::buffer();
    let s = written(|w| {
        wr!(w; "{\n", in 2 { &empty, SNL, &body, SNL }, "}");
        Ok(())
    });
    assert_eq!(s, "{\n  a;\n  \n  b;\n}");
    assert_eq!(cat!("x", 1, "_", -2), "x1_-2");
}

#[test]
fn modelica_lines_become_line_directives() {
    let s = convert_lines(
        "a\n/*#modelicaLine [M.mo:7:3-8:9]*/\nb\n/*#endModelicaLine*/\nc\n",
        "M.c",
    );
    let (head, rest) = s.split_once("#endif\n").unwrap();
    assert!(head.contains("#define OMC_FILE \"M.c\""));
    assert_eq!(rest, "a\n#line 7 \"M.mo\"\nb\n#line 9 OMC_FILE\nc\n");
}

#[test]
fn modelica_line_files_may_contain_colons() {
    let file = if cfg!(windows) { "C:/m/a:b/M.mo" } else { "/m/a:b/M.mo" };
    let s = convert_lines(
        &format!("/*#modelicaLine [{file}:7:3-8:9]*/\nb\n/*#endModelicaLine*/\n"),
        "M.c",
    );
    assert!(s.contains(&format!("#line 7 \"{file}\"\nb\n")));
}
