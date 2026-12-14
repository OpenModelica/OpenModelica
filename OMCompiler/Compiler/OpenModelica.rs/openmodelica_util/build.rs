// The LAPACK the FFI declarations in `src/Lapack.rs` resolve against is
// `openmodelica_lapack`, an ordinary Rust dependency, so nothing is linked here
// for it any more — see that file's `extern crate`.
use std::fmt::Write as _;
use std::path::Path;

fn main() {
    simulation_flags();

    // The wasm target has no C toolchain to compile the shim below with, and the
    // `dynload` that uses it is `cfg`'d out there.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }

    // Runtime error interception shim for external C functions the simulation
    // host calls (see src/runtime_error_shim.c). The `va_list` formatting it
    // performs cannot be written in stable Rust.
    println!("cargo:rerun-if-changed=src/runtime_error_shim.c");
    let mut build = cc::Build::new();
    build.file("src/runtime_error_shim.c");

    // System.gccVersion: omc_config.h's `__VERSION__` for MinGW builds.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        let cc = build.get_compiler();
        let version = ["-dumpfullversion", "-dumpversion"].iter().find_map(|flag| {
            let out = cc.to_command().arg(flag).output().ok()?;
            let v = String::from_utf8(out.stdout).ok()?.trim().to_string();
            (out.status.success() && !v.is_empty()).then_some(v)
        });
        println!("cargo:rustc-env=OMC_GCC_VERSION={}", version.unwrap_or_default());
    }

    build.compile("omrs_runtime_error_shim");

    // libzmq calls the security descriptor functions of advapi32.
    if std::env::var_os("CARGO_FEATURE_ZEROMQ").is_some()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
    {
        println!("cargo:rustc-link-lib=advapi32");
    }
}

/// `$OUT_DIR/simulation_flags.rs`: the flag tables of the C simulation runtime,
/// which System.getSimulationHelpText prints. The C sources are mirrored beside
/// the CMake working copy of this crate (rust_src_sync.cmake).
fn simulation_flags() {
    let dir = Path::new("../../../SimulationRuntime/c/util");
    let read = |file: &str| {
        let path = dir.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let header = read("simulation_options.h");
    let options = read("simulation_options.c");
    let errors = read("omc_error.c");

    let mut out = String::new();
    for (ty, decl) in [("usize", "enum _FLAG\n"), ("i32", "enum _FLAG_TYPE\n")] {
        let mut value = -1i64;
        for element in elements(&block(&header, decl)) {
            value = match element.as_slice() {
                [Tok::Word(_)] => value + 1,
                [Tok::Word(_), Tok::Punct('='), Tok::Word(v)] => v.parse().unwrap(),
                e => panic!("{decl}: unexpected {e:?}"),
            };
            let Tok::Word(name) = element[0] else { unreachable!() };
            writeln!(out, "pub const {name}: {ty} = {value};").unwrap();
        }
    }
    let tables = [
        "FLAG_NAME",
        "FLAG_DESC",
        "FLAG_DETAILED_DESC",
        "GB_METHOD_NAME",
        "GB_METHOD_DESC",
        "GB_NLS_METHOD_NAME",
        "GB_NLS_METHOD_DESC",
        "GB_CTRL_METHOD_NAME",
        "GB_CTRL_METHOD_DESC",
        "GB_INTERPOL_METHOD_NAME",
        "GB_INTERPOL_METHOD_DESC",
        "SOLVER_METHOD_DESC",
        "INIT_METHOD_NAME",
        "INIT_METHOD_DESC",
        "LS_NAME",
        "LS_DESC",
        "LSS_NAME",
        "LSS_DESC",
        "NLS_NAME",
        "NLS_DESC",
        "NEWTONSTRATEGY_NAME",
        "NEWTONSTRATEGY_DESC",
        "JACOBIAN_METHOD_NAME",
        "JACOBIAN_METHOD_DESC",
        "IDA_LS_METHOD_NAME",
        "IDA_LS_METHOD_DESC",
        "NLS_LS_METHOD_NAME",
        "NLS_LS_METHOD_DESC",
    ];
    let tables = tables.iter().map(|t| (*t, &options));
    for (table, src) in tables.chain(["OMC_LOG_STREAM_NAME", "OMC_LOG_STREAM_DESC"].map(|t| (t, &errors))) {
        let toks = block(src, &format!("const char *{table}["));
        let items: Vec<String> = elements(&toks)
            .iter()
            .map(|e| format!("{:?}", string(e, &header)))
            .collect();
        writeln!(out, "pub const {table}: &[&str] = &[{}];", items.join(", ")).unwrap();
    }
    let types: Vec<String> = elements(&block(&options, "const int FLAG_TYPE["))
        .iter()
        .map(|e| match e.as_slice() {
            [Tok::Word(w)] => w.clone(),
            e => panic!("FLAG_TYPE: unexpected {e:?}"),
        })
        .collect();
    writeln!(out, "pub const FLAG_TYPE: &[i32] = &[{}];", types.join(", ")).unwrap();
    let hidden = block(&options, "int omc_flagIsHidden(");
    let hidden: Vec<&str> = hidden
        .windows(2)
        .filter_map(|w| match w {
            [Tok::Word(case), Tok::Word(flag)] if case == "case" => Some(flag.as_str()),
            _ => None,
        })
        .collect();
    writeln!(out, "pub const FLAG_HIDDEN: &[usize] = &[{}];", hidden.join(", ")).unwrap();
    let first = errors
        .split_once("const int firstOMCErrorStream =")
        .expect("firstOMCErrorStream")
        .1;
    let first: usize = first[..first.find(';').unwrap()].trim().parse().unwrap();
    writeln!(out, "pub const FIRST_OMC_ERROR_STREAM: usize = {first};").unwrap();

    let path = Path::new(&std::env::var("OUT_DIR").unwrap()).join("simulation_flags.rs");
    std::fs::write(path, out).unwrap();
}

#[derive(Debug)]
enum Tok {
    Str(String),
    Word(String),
    Punct(char),
}

/// The tokens of the first `{ ... }` after `start` in the C source `src`, braces
/// included. Comments are dropped and adjacent string literals joined.
fn block(src: &str, start: &str) -> Vec<Tok> {
    let at = src.find(start).unwrap_or_else(|| panic!("`{start}` not found"));
    let b = &src.as_bytes()[at + src[at..].find('{').unwrap()..];
    let (mut toks, mut depth, mut i) = (Vec::new(), 0, 0);
    loop {
        match b[i] {
            b'/' if b[i + 1] == b'*' => i += 2 + src_find(&b[i + 2..], b"*/") + 1,
            b'/' if b[i + 1] == b'/' => i += src_find(&b[i..], b"\n"),
            b'"' => {
                let mut s = Vec::new();
                i += 1;
                while b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                        s.push(match b[i] {
                            b'n' => b'\n',
                            b't' => b'\t',
                            b'0' => 0,
                            c @ (b'"' | b'\\' | b'\'') => c,
                            c => panic!("`{start}`: escape \\{}", c as char),
                        });
                    } else {
                        s.push(b[i]);
                    }
                    i += 1;
                }
                let s = String::from_utf8(s).unwrap();
                match toks.last_mut() {
                    Some(Tok::Str(prev)) => prev.push_str(&s),
                    _ => toks.push(Tok::Str(s)),
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                let n = b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .count();
                toks.push(Tok::Word(String::from_utf8(b[i..i + n].to_vec()).unwrap()));
                i += n - 1;
            }
            c if c.is_ascii_whitespace() => {}
            c => {
                depth += (c == b'{') as i32 - (c == b'}') as i32;
                toks.push(Tok::Punct(c as char));
                if depth == 0 {
                    return toks;
                }
            }
        }
        i += 1;
    }
}

fn src_find(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("unterminated comment")
}

/// The string an initializer element is: literals and `EXPANDSTRING(DEFINE)`
/// with DEFINE from `header`.
fn string(element: &[&Tok], header: &str) -> String {
    let mut s = String::new();
    let mut rest = element;
    while !rest.is_empty() {
        rest = match rest {
            [Tok::Str(lit), rest @ ..] => {
                s.push_str(lit);
                rest
            }
            [
                Tok::Word(m),
                Tok::Punct('('),
                Tok::Word(name),
                Tok::Punct(')'),
                rest @ ..,
            ] if m == "EXPANDSTRING" => {
                let line = header.lines().find_map(|l| l.strip_prefix(&format!("#define {name} ")));
                s.push_str(line.unwrap_or_else(|| panic!("#define {name} not found")).trim());
                rest
            }
            e => panic!("unexpected {e:?}"),
        };
    }
    s
}

/// The comma-separated elements of a block from `block`.
fn elements(toks: &[Tok]) -> Vec<Vec<&Tok>> {
    let mut items = vec![Vec::new()];
    for t in &toks[1..toks.len() - 1] {
        match t {
            Tok::Punct(',') => items.push(Vec::new()),
            t => items.last_mut().unwrap().push(t),
        }
    }
    items.retain(|e| !e.is_empty());
    items
}
