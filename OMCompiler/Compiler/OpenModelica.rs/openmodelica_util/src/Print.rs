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
