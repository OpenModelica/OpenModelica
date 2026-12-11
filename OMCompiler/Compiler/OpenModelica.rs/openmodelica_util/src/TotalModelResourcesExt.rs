// Manually written file.
//
// The `external "C"` function of `OMCompiler/Compiler/Util/TotalModelResourcesExt.mo`:
// the file operations of `Script/TotalModelResources.mo`, which saves the
// resources of a total model.

#![allow(non_snake_case)]

use std::collections::HashSet;

use arcstr::ArcStr;
use metamodelica::List;
use openmodelica_wasi::fs;

/// A directory with this file is a wasm library bundle, which is copied whole.
const BUNDLE_MANIFEST: &str = "omc-externals.json";

pub fn copyUsedFiles(
    directory: ArcStr,
    destination: ArcStr,
    includes: List<ArcStr>,
    libraries: List<ArcStr>,
    binaryDirectories: List<ArcStr>,
) {
    let mut copied = HashSet::new();
    for include in includes.iter() {
        for name in included_files(include) {
            copy_include(&name, "", &directory, &destination, &mut copied);
        }
    }

    let libraries: Vec<&str> = libraries.iter().map(|l| l.as_str()).collect();
    if libraries.is_empty() {
        return;
    }
    copy_library_directory(&libraries, &directory, &destination);

    let platform = crate::System::modelicaPlatform();
    for bin in binaryDirectories.iter().filter(|d| fs::is_dir(d)) {
        // The package manager builds the libraries for this platform in the
        // directory itself, and those for other targets in subdirectories.
        copy_library_files(&libraries, bin, &format!("{destination}/{platform}"));
        for sub in fs::read_dir(bin).unwrap_or_default().into_iter().filter(|e| e.is_dir) {
            let to = if sub.name == "Library" {
                destination.to_string()
            } else {
                format!("{destination}/{}", sub.name)
            };
            copy_library_directory(&libraries, &format!("{bin}/{}", sub.name), &to);
        }
    }
}

/// The names that the `#include` lines of C code include.
fn included_files(code: &str) -> Vec<String> {
    code.lines()
        .filter_map(|line| {
            let rest = line
                .trim_start()
                .strip_prefix('#')?
                .trim_start()
                .strip_prefix("include")?
                .trim_start();
            let close = match rest.chars().next()? {
                '"' => '"',
                '<' => '>',
                _ => return None,
            };
            let rest = &rest[1..];
            rest.find(close).map(|end| rest[..end].to_string())
        })
        .collect()
}

/// Copies an included file that is in `directory`, looked up like a C compiler
/// does: beside the including file first. `including_dir` is relative to
/// `directory`.
fn copy_include(name: &str, including_dir: &str, directory: &str, destination: &str, copied: &mut HashSet<String>) {
    let candidates = if including_dir.is_empty() {
        vec![name.to_string()]
    } else {
        vec![format!("{including_dir}/{name}"), name.to_string()]
    };
    for rel in candidates {
        let file = format!("{directory}/{rel}");
        if rel.split('/').any(|s| s == "..") || !fs::is_file(&file) {
            continue;
        }
        if copied.insert(rel.clone()) {
            copy(&file, &format!("{destination}/{rel}"));
            let dir = rel.rsplit_once('/').map_or("", |(d, _)| d);
            for n in included_files(&fs::read_to_string(&file).unwrap_or_default()) {
                copy_include(&n, dir, directory, destination, copied);
            }
        }
        return;
    }
}

fn copy_library_directory(libraries: &[&str], directory: &str, destination: &str) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let has_library = entries.iter().any(|e| !e.is_dir && is_library_file(&e.name, libraries));
    if has_library && entries.iter().any(|e| !e.is_dir && e.name == BUNDLE_MANIFEST) {
        copy(directory, destination);
        return;
    }
    copy_library_files(libraries, directory, destination);
    for e in entries.iter().filter(|e| e.is_dir) {
        copy_library_directory(
            libraries,
            &format!("{directory}/{}", e.name),
            &format!("{destination}/{}", e.name),
        );
    }
}

fn copy_library_files(libraries: &[&str], directory: &str, destination: &str) {
    for e in fs::read_dir(directory).unwrap_or_default() {
        if !e.is_dir && is_library_file(&e.name, libraries) {
            let (from, to) = (format!("{directory}/{}", e.name), format!("{destination}/{}", e.name));
            if !copy_library_link(&from, &to, libraries) {
                copy(&from, &to);
            }
        }
    }
}

/// Copies a link such as `libfoo.so -> libfoo.so.1` as a link, if it refers to
/// another library file in the same directory, which is copied too.
#[cfg(unix)]
fn copy_library_link(from: &str, to: &str, libraries: &[&str]) -> bool {
    let Ok(target) = std::fs::read_link(from) else {
        return false;
    };
    let Some(name) = target
        .to_str()
        .filter(|t| !t.contains('/') && is_library_file(t, libraries))
    else {
        return false;
    };
    if let Some((parent, _)) = to.rsplit_once('/') {
        let _ = fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(to);
    std::os::unix::fs::symlink(name, to).is_ok()
}

#[cfg(not(unix))]
fn copy_library_link(_from: &str, _to: &str, _libraries: &[&str]) -> bool {
    false
}

/// `lib<name>.*` or `<name>.*`, e.g. `libfoo.so.1`, `foo.dll` and `foo.wasm`.
fn is_library_file(file: &str, libraries: &[&str]) -> bool {
    let named = |prefix: &str, lib: &str| {
        file.strip_prefix(prefix)
            .and_then(|r| r.strip_prefix(lib))
            .is_some_and(|r| r.starts_with('.'))
    };
    libraries.iter().any(|lib| named("lib", lib) || named("", lib))
}

fn copy(from: &str, to: &str) {
    if let Some((parent, _)) = to.rsplit_once('/') {
        let _ = fs::create_dir_all(parent);
    }
    if !crate::System::copyPath(ArcStr::from(from), ArcStr::from(to)) {
        let _ = crate::Error::addMessage(
            openmodelica_error::ErrorTypes::Message {
                id: -1,
                ty: openmodelica_error::ErrorTypes::MessageType::SCRIPTING,
                severity: openmodelica_error::ErrorTypes::Severity::ERROR,
                message: ArcStr::from("Failed to copy %s to %s."),
            },
            metamodelica::cons(
                ArcStr::from(from),
                metamodelica::cons(ArcStr::from(to), metamodelica::nil()),
            ),
        );
    }
}
