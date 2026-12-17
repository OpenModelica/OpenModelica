// mmtorust-replaces: Text emptyTxt isEmpty writeStr writeTok writeText softNewLine
// mmtorust-replaces: newLine pushBlock popBlock pushIter popIter nextIter getIteri_i0
// mmtorust-replaces: textStringBuf strTokText textStrTok stringText strTokString
// mmtorust-replaces: redirectToFile closeFile
// mmtorust-drops: writeChars writeLineOrStr takeLineOrString isAtStartOfLine
// mmtorust-drops: isAtStartOfLineTok tokensString tokensFile tokString tokFileText
// mmtorust-drops: tokFile stringListString stringListFile blockString
// mmtorust-drops: iterSeparatorString iterSeparatorAlignWrapString iterAlignWrapString
// mmtorust-drops: tryWrapString blockFile iterSeparatorFile iterSeparatorAlignWrapFile
// mmtorust-drops: iterAlignWrapFile tryWrapFile getTextOpaqueFile stringFile
// mmtorust-drops: newlineFile textFileTell handleTok
// mmtorust-exports: TextWriter push_xml push_int
//
// The text engine of Tpl.mo. A text is a (buffer, length) view of an
// append-only token vector: appending to the handle that owns the tip pushes
// in place, appending to any other handle copies its prefix first, so clones
// are O(1) and the persistent semantics of Tpl.mo's cons list hold.

use super::*;
use metamodelica::List;
use metamodelica::gc::{MMTrace, MMVisitor};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
enum Tok {
    NewLine,
    Str(ArcStr),
    Line(ArcStr),
    Block(Toks, metamodelica::Ref<BlockType>),
    /// ST_STRING_LIST or ST_BLOCK built by generated code.
    Mm(metamodelica::Ref<StringToken>),
}

impl Tok {
    fn from_mm(tok: &metamodelica::Ref<StringToken>) -> Tok {
        match &**tok {
            StringToken::ST_NEW_LINE => Tok::NewLine,
            StringToken::ST_STRING { value } => Tok::Str(value.clone()),
            StringToken::ST_LINE { line } => Tok::Line(line.clone()),
            _ => Tok::Mm(tok.clone()),
        }
    }

    fn to_mm(&self) -> metamodelica::Ref<StringToken> {
        match self {
            Tok::NewLine => interned_ST_NEW_LINE(),
            Tok::Str(s) => metamodelica::Ref::new(StringToken::ST_STRING { value: s.clone() }),
            Tok::Line(s) => metamodelica::Ref::new(StringToken::ST_LINE { line: s.clone() }),
            Tok::Block(toks, bt) => metamodelica::Ref::new(StringToken::ST_BLOCK {
                tokens: toks.to_mm_list(),
                blockType: bt.clone(),
            }),
            Tok::Mm(t) => t.clone(),
        }
    }

    fn at_start_of_line(&self) -> bool {
        match self {
            Tok::NewLine | Tok::Line(_) => true,
            Tok::Str(_) => false,
            Tok::Block(toks, _) => toks.last().is_some_and(|t| t.at_start_of_line()),
            Tok::Mm(t) => mm_at_start_of_line(t),
        }
    }
}

fn mm_at_start_of_line(tok: &metamodelica::Ref<StringToken>) -> bool {
    match &**tok {
        StringToken::ST_NEW_LINE | StringToken::ST_LINE { .. } => true,
        StringToken::ST_STRING_LIST { lastHasNewLine, .. } => *lastHasNewLine,
        // the list is reversed: its head is the last token
        StringToken::ST_BLOCK { tokens, .. } => match &**tokens {
            ListNode::Cons { head, .. } => mm_at_start_of_line(head),
            ListNode::Nil => false,
        },
        StringToken::ST_STRING { .. } => false,
    }
}

impl MMTrace for Tok {
    fn mm_accept(&self, v: &mut dyn MMVisitor) -> std::result::Result<(), ()> {
        match self {
            Tok::NewLine | Tok::Str(_) | Tok::Line(_) => Ok(()),
            Tok::Block(toks, bt) => {
                toks.mm_accept(v)?;
                bt.mm_accept(v)
            }
            Tok::Mm(t) => t.mm_accept(v),
        }
    }
}

const MIN_CAP: usize = 8;

/// Append-only token storage: a fixed allocation plus the count of tokens
/// written into it, so a reader can borrow a token in place.
///
/// The allocation is only ever reallocated through `&mut self`, i.e. while the
/// `Rc` is unshared and the borrow checker guarantees no `&Tok` is outstanding.
/// A shared buffer that runs out of room is forked instead (`Toks::push`), which
/// is the same thing that already happens when two views race for the tip.
struct Buf {
    data: *mut Tok,
    cap: usize,
    len: Cell<usize>,
}

impl Buf {
    fn with_capacity(cap: usize) -> Buf {
        let cap = cap.max(MIN_CAP);
        let layout = std::alloc::Layout::array::<Tok>(cap).unwrap();
        let data = unsafe { std::alloc::alloc(layout) } as *mut Tok;
        if data.is_null() {
            std::alloc::handle_alloc_error(layout);
        }
        Buf {
            data,
            cap,
            len: Cell::new(0),
        }
    }

    /// Appends iff the caller's view owns the tip and there is room; hands the
    /// token back otherwise, for the caller to grow or fork.
    fn push_at(&self, len: usize, tok: Tok) -> std::result::Result<(), Tok> {
        if len == self.cap || self.len.get() != len {
            return Err(tok);
        }
        unsafe { self.data.add(len).write(tok) };
        self.len.set(len + 1);
        Ok(())
    }

    /// Appends to a buffer no one else can reach yet. The caller guarantees the
    /// room.
    fn push_unshared(&mut self, tok: Tok) {
        let len = *self.len.get_mut();
        debug_assert!(len < self.cap);
        unsafe { self.data.add(len).write(tok) };
        *self.len.get_mut() = len + 1;
    }

    /// Doubles the allocation, *moving* the tokens rather than cloning them.
    /// Sound only because `&mut self` proves the buffer is unshared.
    fn grow(&mut self) {
        let len = *self.len.get_mut();
        let cap = self.cap * 2;
        let layout = std::alloc::Layout::array::<Tok>(cap).unwrap();
        let data = unsafe { std::alloc::alloc(layout) } as *mut Tok;
        if data.is_null() {
            std::alloc::handle_alloc_error(layout);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(self.data, data, len);
            std::alloc::dealloc(
                self.data as *mut u8,
                std::alloc::Layout::array::<Tok>(self.cap).unwrap(),
            );
        }
        self.data = data;
        self.cap = cap;
    }

    /// # Safety
    /// `i` must be below a length this buffer has published — every `Toks`
    /// view's `len` is, because a view copies the length the buffer had when the
    /// view was taken and a *shared* buffer only ever grows its length.
    unsafe fn get(&self, i: usize) -> &Tok {
        debug_assert!(i < self.len.get());
        unsafe { &*self.data.add(i) }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe {
            for i in 0..*self.len.get_mut() {
                std::ptr::drop_in_place(self.data.add(i));
            }
            std::alloc::dealloc(
                self.data as *mut u8,
                std::alloc::Layout::array::<Tok>(self.cap).unwrap(),
            );
        }
    }
}

/// The tokens of a text in output order: a prefix view of a shared buffer.
#[derive(Clone, Default)]
struct Toks {
    buf: Option<Rc<Buf>>,
    len: usize,
}

impl Toks {
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn get(&self, i: usize) -> &Tok {
        debug_assert!(i < self.len);
        unsafe { self.buf.as_ref().unwrap().get(i) }
    }

    fn last(&self) -> Option<&Tok> {
        if self.len == 0 {
            None
        } else {
            Some(self.get(self.len - 1))
        }
    }

    fn push(&mut self, tok: Tok) {
        let tok = match &mut self.buf {
            None => tok,
            Some(rc) => match rc.push_at(self.len, tok) {
                Ok(()) => {
                    self.len += 1;
                    return;
                }
                Err(tok) => match Rc::get_mut(rc) {
                    // Sole owner of a full buffer: grow it in place.
                    Some(buf) if buf.len.get() == self.len => {
                        buf.grow();
                        buf.push_unshared(tok);
                        self.len += 1;
                        return;
                    }
                    _ => tok,
                },
            },
        };
        // Another view owns the tip, or holds a prefix of a buffer we would
        // have to reallocate; fork off a copy of our own prefix.
        let mut fresh = Buf::with_capacity((self.len + 1).next_power_of_two());
        for i in 0..self.len {
            fresh.push_unshared(self.get(i).clone());
        }
        fresh.push_unshared(tok);
        self.buf = Some(Rc::new(fresh));
        self.len += 1;
    }

    fn same_buf(&self, other: &Toks) -> bool {
        matches!((&self.buf, &other.buf), (Some(a), Some(b)) if Rc::ptr_eq(a, b))
    }

    fn snapshot(&self) -> Toks {
        if self.len == 0 {
            return Toks::default();
        }
        let mut fresh = Buf::with_capacity(self.len);
        for i in 0..self.len {
            fresh.push_unshared(self.get(i).clone());
        }
        Toks {
            buf: Some(Rc::new(fresh)),
            len: self.len,
        }
    }

    /// `Tpl.Tokens` keeps the tokens reversed.
    fn to_mm_list(&self) -> Tokens {
        let mut lst = nil();
        for i in 0..self.len {
            lst = cons(self.get(i).to_mm(), lst);
        }
        lst
    }
}

impl MMTrace for Toks {
    fn mm_accept(&self, v: &mut dyn MMVisitor) -> std::result::Result<(), ()> {
        let Some(buf) = &self.buf else { return Ok(()) };
        if !v.visit_shared(Rc::as_ptr(buf) as *const (), Rc::strong_count(buf), "Tpl::Toks") {
            return Ok(());
        }
        let r = (0..self.len).try_for_each(|i| self.get(i).mm_accept(v));
        v.leave_shared();
        r
    }
}

#[derive(Clone, Default)]
pub struct MemText {
    toks: Toks,
    /// Open blocks, innermost first: the tokens written before the block was
    /// pushed, and the block type.
    stack: List<(Toks, metamodelica::Ref<BlockType>)>,
}

struct FileBlock {
    bt: metamodelica::Ref<BlockType>,
    nchars: i32,
    aind: i32,
    isstart: bool,
    /// Bytes written when the block was pushed; tells whether it is still empty.
    tell: i64,
    /// Separator to write before the next token of an iteration.
    septok: Option<metamodelica::Ref<StringToken>>,
}

struct FileState {
    nchars: i32,
    aind: i32,
    isstart: bool,
    written: i64,
    /// Open blocks, innermost last.
    blocks: Vec<FileBlock>,
}

pub struct FileText {
    file: File::File,
    state: RefCell<FileState>,
}

#[derive(Clone)]
pub enum Text {
    Mem(MemText),
    File(Rc<FileText>),
}

impl Default for Text {
    fn default() -> Self {
        Text::Mem(MemText::default())
    }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Text::Mem(m) => write!(
                f,
                "MEM_TEXT({} tokens, {} open blocks)",
                m.toks.len,
                listLength(m.stack.clone())
            ),
            Text::File(t) => write!(f, "FILE_TEXT({:?})", t.file),
        }
    }
}

impl MMTrace for Text {
    fn mm_accept(&self, v: &mut dyn MMVisitor) -> std::result::Result<(), ()> {
        match self {
            Text::Mem(m) => {
                m.toks.mm_accept(v)?;
                m.stack.mm_accept(v)
            }
            Text::File(t) => {
                if !v.visit_shared(Rc::as_ptr(t) as *const (), Rc::strong_count(t), "Tpl::FileText") {
                    return Ok(());
                }
                let r = match t.state.try_borrow() {
                    Ok(g) => g.blocks.iter().try_for_each(|b| {
                        b.bt.mm_accept(v)?;
                        b.septok.mm_accept(v)
                    }),
                    Err(_) => Err(()),
                };
                v.leave_shared();
                r
            }
        }
    }
}

thread_local! { static __EMPTY_TXT_TLS: Text = Text::default(); }

pub fn emptyTxt() -> Text {
    __EMPTY_TXT_TLS.with(Text::clone)
}

fn mem(toks: Toks) -> Text {
    Text::Mem(MemText { toks, stack: nil() })
}

fn trace_fail(msg: &'static str) -> &'static str {
    if Flags::isSet(Flags::FAILTRACE.clone()).unwrap_or(false) {
        let _ = Debug::trace(ArcStr::from(msg));
    }
    "fail"
}

pub fn isEmpty(txt: Text) -> bool {
    match &txt {
        Text::Mem(m) => m.toks.is_empty(),
        Text::File(_) => false,
    }
}

pub fn writeStr(mut inText: Text, inStr: ArcStr) -> Result<Text> {
    if inStr.is_empty() {
        return Ok(inText);
    }
    if !inStr.as_bytes().contains(&b'\n') {
        match &mut inText {
            Text::Mem(m) => m.toks.push(Tok::Str(inStr)),
            Text::File(f) => stringFile(&f.file, &mut f.state.borrow_mut(), &inStr, false)?,
        }
        return Ok(inText);
    }
    writeChars(inText, &inStr)
}

/// A string with new-lines becomes lines (`ST_LINE`, "\r\n" normalised to
/// "\n") and bare new-lines; a trailing segment without new-line stays a
/// string.
fn writeChars(mut inText: Text, s: &str) -> Result<Text> {
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('\n') {
            newLine_inplace(&mut inText)?;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("\r\n") {
            newLine_inplace(&mut inText)?;
            rest = r;
        } else {
            match rest.find('\n') {
                None => {
                    writeLineOrStr(&mut inText, ArcStr::from(rest), false)?;
                    rest = "";
                }
                Some(p) => {
                    let seg_end = if rest.as_bytes()[p - 1] == b'\r' { p - 1 } else { p };
                    let mut line = String::with_capacity(seg_end + 1);
                    line.push_str(&rest[..seg_end]);
                    line.push('\n');
                    writeLineOrStr(&mut inText, ArcStr::from(line), true)?;
                    rest = &rest[p + 1..];
                }
            }
        }
    }
    Ok(inText)
}

fn writeLineOrStr(txt: &mut Text, s: ArcStr, is_line: bool) -> Result<()> {
    if s.is_empty() {
        return Ok(());
    }
    match txt {
        Text::Mem(m) => m.toks.push(if is_line { Tok::Line(s) } else { Tok::Str(s) }),
        Text::File(f) => stringFile(&f.file, &mut f.state.borrow_mut(), &s, is_line)?,
    }
    Ok(())
}

pub fn writeTok(mut inText: Text, inToken: metamodelica::Ref<StringToken>) -> Result<Text> {
    match &*inToken {
        StringToken::ST_BLOCK { tokens, .. } if tokens.is_empty() => return Ok(inText),
        StringToken::ST_STRING { value } if value.is_empty() => return Ok(inText),
        _ => {}
    }
    match &mut inText {
        Text::Mem(m) => m.toks.push(Tok::from_mm(&inToken)),
        Text::File(f) => {
            let st = &mut *f.state.borrow_mut();
            tokFileText(&f.file, st, &Tok::from_mm(&inToken), true)?;
        }
    }
    Ok(inText)
}

pub fn writeText(mut inText: Text, inTextToWrite: Text) -> Result<Text> {
    let Text::Mem(other) = inTextToWrite else {
        return Err(trace_fail(
            "-!!!Tpl.writeText failed - incomplete text was passed to be written\n",
        ));
    };
    if other.toks.is_empty() {
        return Ok(inText);
    }
    if !other.stack.is_empty() {
        return Err(trace_fail(
            "-!!!Tpl.writeText failed - incomplete text was passed to be written\n",
        ));
    }
    match &mut inText {
        Text::Mem(m) => {
            // Embedding a text into its own buffer would make the buffer refer to itself.
            let toks = if m.toks.same_buf(&other.toks) {
                other.toks.snapshot()
            } else {
                other.toks
            };
            m.toks.push(Tok::Block(toks, interned_BT_TEXT()));
        }
        Text::File(f) => {
            let st = &mut *f.state.borrow_mut();
            for i in 0..other.toks.len {
                tokFileText(&f.file, st, other.toks.get(i), true)?;
            }
        }
    }
    Ok(inText)
}

pub fn softNewLine(mut inText: Text) -> Result<Text> {
    match &mut inText {
        Text::Mem(m) => {
            if m.toks.last().is_some_and(|t| !t.at_start_of_line()) {
                m.toks.push(Tok::NewLine);
            }
        }
        Text::File(f) => {
            let st = &mut *f.state.borrow_mut();
            if !st.isstart {
                newlineFile(&f.file, st)?;
            }
        }
    }
    Ok(inText)
}

pub fn newLine(mut inText: Text) -> Result<Text> {
    newLine_inplace(&mut inText)?;
    Ok(inText)
}

fn newLine_inplace(txt: &mut Text) -> Result<()> {
    match txt {
        Text::Mem(m) => m.toks.push(Tok::NewLine),
        Text::File(f) => newlineFile(&f.file, &mut f.state.borrow_mut())?,
    }
    Ok(())
}

pub fn pushBlock(mut txt: Text, inBlockType: metamodelica::Ref<BlockType>) -> Result<Text> {
    match &mut txt {
        Text::Mem(m) => {
            let toks = std::mem::take(&mut m.toks);
            m.stack = cons((toks, inBlockType), std::mem::take(&mut m.stack));
        }
        Text::File(f) => pushBlockFile(&mut f.state.borrow_mut(), inBlockType),
    }
    Ok(txt)
}

fn pushBlockFile(st: &mut FileState, bt: metamodelica::Ref<BlockType>) {
    let (nchars, aind, isstart) = (st.nchars, st.aind, st.isstart);
    st.blocks.push(FileBlock {
        bt: bt.clone(),
        nchars,
        aind,
        isstart,
        tell: st.written,
        septok: None,
    });
    match &*bt {
        BlockType::BT_INDENT { width } => {
            st.nchars = nchars + width;
            st.aind = aind + width;
        }
        BlockType::BT_ABS_INDENT { width } => {
            if isstart {
                st.nchars = 0;
            }
            st.aind = *width;
        }
        BlockType::BT_REL_INDENT { offset } => st.aind = aind + offset,
        BlockType::BT_ANCHOR { offset } => st.aind = nchars + offset,
        _ => {}
    }
}

pub fn popBlock(mut txt: Text) -> Result<Text> {
    match &mut txt {
        Text::Mem(m) => {
            let (mut outer, bt) = match &*m.stack {
                ListNode::Cons { head, .. } => head.clone(),
                ListNode::Nil => {
                    return Err(trace_fail(
                        "-!!!Tpl.popBlock failed - probably pushBlock and popBlock are not well balanced !\n",
                    ));
                }
            };
            let inner = std::mem::take(&mut m.toks);
            if !inner.is_empty() {
                outer.push(Tok::Block(inner, bt));
            }
            m.toks = outer;
            m.stack = listRest(std::mem::take(&mut m.stack))?;
        }
        Text::File(f) => {
            let st = &mut *f.state.borrow_mut();
            let Some(blk) = st.blocks.pop() else {
                return Err(trace_fail(
                    "-!!!Tpl.popBlock failed - probably pushBlock and popBlock are not well balanced !\n",
                ));
            };
            match &*blk.bt {
                BlockType::BT_INDENT { .. } => {
                    if st.isstart {
                        st.nchars = blk.nchars;
                    }
                    st.aind = blk.aind;
                }
                BlockType::BT_ABS_INDENT { .. } | BlockType::BT_REL_INDENT { .. } | BlockType::BT_ANCHOR { .. } => {
                    if st.isstart && st.written == blk.tell {
                        st.nchars = blk.nchars;
                    } else if st.isstart {
                        st.nchars = blk.aind;
                    }
                    st.aind = blk.aind;
                }
                _ => {}
            }
        }
    }
    Ok(txt)
}

pub fn pushIter(mut txt: Text, inIterOptions: metamodelica::Ref<IterOptions>) -> Result<Text> {
    let i0 = inIterOptions.startIndex0;
    match &mut txt {
        Text::Mem(m) => {
            let toks = std::mem::take(&mut m.toks);
            let iter = metamodelica::Ref::new(BlockType::BT_ITER {
                options: inIterOptions,
                index0: Mutable::create(i0),
            });
            let stack = std::mem::take(&mut m.stack);
            m.stack = cons((Toks::default(), iter), cons((toks, interned_BT_TEXT()), stack));
        }
        Text::File(f) => {
            if inIterOptions.alignNum != 0 || inIterOptions.wrapWidth != 0 {
                Error::addInternalError(
                    literal!("Tpl.mo FILE_TEXT does not support aligning or wrapping elements"),
                    metamodelica::sourceInfo!("Template/Tpl.mo"),
                )?;
                return Err("fail");
            }
            let iter = metamodelica::Ref::new(BlockType::BT_ITER {
                options: inIterOptions,
                index0: Mutable::create(i0),
            });
            pushBlockFile(&mut f.state.borrow_mut(), iter);
        }
    }
    Ok(txt)
}

pub fn popIter(mut txt: Text) -> Result<Text> {
    const MSG: &str = "-!!!Tpl.popIter failed - probably pushIter and popIter are not well balanced or something was written between the last nextIter and popIter ?\n";
    match &mut txt {
        Text::Mem(m) => {
            if !m.toks.is_empty() {
                return Err(trace_fail(MSG));
            }
            let (items, bt, mut outer, rest) = match &*m.stack {
                ListNode::Cons {
                    head: (items, bt),
                    tail,
                } => match &**tail {
                    ListNode::Cons {
                        head: (outer, _),
                        tail: rest,
                    } => (items.clone(), bt.clone(), outer.clone(), rest.clone()),
                    ListNode::Nil => return Err(trace_fail(MSG)),
                },
                ListNode::Nil => return Err(trace_fail(MSG)),
            };
            if !items.is_empty() {
                outer.push(Tok::Block(items, bt));
            }
            m.toks = outer;
            m.stack = rest;
        }
        Text::File(f) => {
            if f.state.borrow_mut().blocks.pop().is_none() {
                return Err(trace_fail(MSG));
            }
        }
    }
    Ok(txt)
}

pub fn nextIter(mut txt: Text) -> Result<Text> {
    fn non_iteration() -> &'static str {
        let _ = Error::addInternalError(
            literal!("-!!!Tpl.nextIter failed - nextIter was called in a non-iteration context?"),
            metamodelica::sourceInfo!("Template/Tpl.mo"),
        );
        "fail"
    }
    match &mut txt {
        Text::Mem(m) => {
            let (mut items, bt, rest) = match &*m.stack {
                ListNode::Cons {
                    head: (items, bt),
                    tail,
                } if matches!(&**bt, BlockType::BT_ITER { .. }) => (items.clone(), bt.clone(), tail.clone()),
                _ => return Err(non_iteration()),
            };
            let BlockType::BT_ITER { options, index0 } = &*bt else {
                unreachable!()
            };
            let item = if m.toks.is_empty() {
                options.empty.as_ref().map(Tok::from_mm)
            } else if m.toks.len == 1 {
                Some(m.toks.get(0).clone())
            } else {
                Some(Tok::Block(std::mem::take(&mut m.toks), interned_BT_TEXT()))
            };
            if let Some(item) = item {
                Mutable::update(index0.clone(), Mutable::access(index0.clone()) + 1);
                items.push(item);
                m.toks = Toks::default();
                m.stack = cons((items, bt), rest);
            }
        }
        Text::File(f) => {
            let st = &mut *f.state.borrow_mut();
            let Some(blk) = st.blocks.last() else {
                return Err(non_iteration());
            };
            let (bt, blk_tell) = (blk.bt.clone(), blk.tell);
            let BlockType::BT_ITER { options, index0 } = &*bt else {
                return Err(non_iteration());
            };
            let tellpos = st.written;
            let have_token = if blk_tell != tellpos {
                st.blocks.last_mut().unwrap().tell = tellpos;
                true
            } else {
                match &options.empty {
                    None => false,
                    Some(emptok) => {
                        Mutable::update(index0.clone(), Mutable::access(index0.clone()) + 1);
                        tokFileText(&f.file, st, &Tok::from_mm(emptok), true)?;
                        true
                    }
                }
            };
            if have_token {
                let cur = Mutable::access(index0.clone());
                st.blocks.last_mut().unwrap().septok = options.separator.clone();
                Mutable::update(index0.clone(), cur + 1);
            }
        }
    }
    Ok(txt)
}

pub fn getIteri_i0(inText: Text) -> Result<i32> {
    const MSG: &str = "-!!!Tpl.getIter_i0 failed - getIter_i0 was called in a non-iteration context ? \n";
    match &inText {
        Text::Mem(m) => match &*m.stack {
            ListNode::Cons { head: (_, bt), .. } => match &**bt {
                BlockType::BT_ITER { index0, .. } => Ok(Mutable::access(index0.clone())),
                _ => Err(trace_fail(MSG)),
            },
            ListNode::Nil => Err(trace_fail(MSG)),
        },
        Text::File(f) => {
            let st = f.state.borrow_mut();
            match st.blocks.last().map(|b| &*b.bt) {
                Some(BlockType::BT_ITER { index0, .. }) => Ok(Mutable::access(index0.clone())),
                _ => Err(trace_fail(MSG)),
            }
        }
    }
}

// ── rendering ────────────────────────────────────────────────────────────────

trait Sink {
    fn write(&mut self, s: &str);
    fn space(&mut self, n: i32);
    fn pos(&self) -> i64;
    /// Position after a string written at the start of a line: measured for the
    /// print buffer but computed for files, which differs for a negative indent.
    fn start_pos(&self, nchars: i32, len: i32, written: i32) -> i32;
}

struct BufSink<'a>(&'a mut String);

impl Sink for BufSink<'_> {
    fn write(&mut self, s: &str) {
        self.0.push_str(s);
    }
    fn space(&mut self, n: i32) {
        for _ in 0..n {
            self.0.push(' ');
        }
    }
    fn pos(&self) -> i64 {
        self.0.len() as i64
    }
    fn start_pos(&self, _nchars: i32, _len: i32, written: i32) -> i32 {
        written
    }
}

struct FileSink<'a> {
    file: &'a File::File,
    written: &'a mut i64,
    err: Option<&'static str>,
}

impl FileSink<'_> {
    fn check(&mut self, r: Result<()>) {
        if let Err(e) = r
            && self.err.is_none()
        {
            self.err = Some(e);
        }
    }
}

impl Sink for FileSink<'_> {
    fn write(&mut self, s: &str) {
        *self.written += s.len() as i64;
        let r = File::write_str(self.file, s);
        self.check(r);
    }
    fn space(&mut self, n: i32) {
        *self.written += n.max(0) as i64;
        let r = File::write_space(self.file, n);
        self.check(r);
    }
    fn pos(&self) -> i64 {
        *self.written
    }
    fn start_pos(&self, nchars: i32, len: i32, _written: i32) -> i32 {
        nchars + len
    }
}

/// The token source of a block: a text buffer, or a `Tpl.Tokens` list in
/// output order.
enum Items<'a> {
    Buf(&'a Toks),
    Vec(Vec<Tok>),
}

impl Items<'_> {
    fn len(&self) -> usize {
        match self {
            Items::Buf(t) => t.len,
            Items::Vec(v) => v.len(),
        }
    }
    fn get(&self, i: usize) -> &Tok {
        match self {
            Items::Buf(t) => t.get(i),
            Items::Vec(v) => &v[i],
        }
    }
    fn from_mm_list(toks: &Tokens) -> Items<'static> {
        let mut v: Vec<Tok> = toks.iter().map(Tok::from_mm).collect();
        v.reverse();
        Items::Vec(v)
    }
}

type Pos = (i32, bool, i32);

fn tok<S: Sink>(s: &mut S, t: &Tok, (nchars, isstart, aind): Pos) -> Pos {
    match t {
        Tok::NewLine => {
            s.write("\n");
            (aind, true, aind)
        }
        Tok::Str(str) => {
            if isstart {
                let p0 = s.pos();
                s.space(nchars);
                s.write(str);
                (
                    s.start_pos(nchars, str.len() as i32, (s.pos() - p0) as i32),
                    false,
                    aind,
                )
            } else {
                s.write(str);
                (nchars + str.len() as i32, false, aind)
            }
        }
        Tok::Line(str) => {
            if isstart {
                s.space(nchars);
            }
            s.write(str);
            (aind, true, aind)
        }
        Tok::Block(toks, bt) => block(s, bt, &Items::Buf(toks), (nchars, isstart, aind)),
        Tok::Mm(t) => match &**t {
            StringToken::ST_STRING_LIST { strList, .. } => stringList(s, strList, (nchars, isstart, aind)),
            StringToken::ST_BLOCK { tokens, blockType } => {
                block(s, blockType, &Items::from_mm_list(tokens), (nchars, isstart, aind))
            }
            _ => tok(s, &Tok::from_mm(t), (nchars, isstart, aind)),
        },
    }
}

fn tokens<S: Sink>(s: &mut S, items: &Items, from: usize, mut pos: Pos) -> Pos {
    for i in from..items.len() {
        pos = tok(s, items.get(i), pos);
    }
    pos
}

fn stringList<S: Sink>(s: &mut S, strs: &List<ArcStr>, (mut nchars, mut isstart, aind): Pos) -> Pos {
    for str in strs {
        if str.is_empty() {
            continue;
        }
        let has_nl = str.ends_with('\n');
        if isstart {
            let p0 = s.pos();
            s.space(nchars);
            s.write(str);
            let written = (s.pos() - p0) as i32;
            nchars = if has_nl {
                aind
            } else {
                s.start_pos(nchars, str.len() as i32, written)
            };
        } else {
            s.write(str);
            nchars = if has_nl { aind } else { nchars + str.len() as i32 };
        }
        isstart = has_nl;
    }
    (aind, isstart, aind)
}

fn block<S: Sink>(s: &mut S, bt: &BlockType, items: &Items, (nchars, isstart, aind): Pos) -> Pos {
    // Every indenting block pops its indent when it ends at the start of a line.
    let indented = |s: &mut S, pos: Pos| -> Pos {
        let p0 = s.pos();
        let (tsnchars, st, _) = tokens(s, items, 0, pos);
        let nc = if isstart && s.pos() == p0 {
            nchars
        } else if st {
            aind
        } else {
            tsnchars
        };
        (nc, st, aind)
    };
    match bt {
        BlockType::BT_TEXT => tokens(s, items, 0, (nchars, isstart, aind)),
        BlockType::BT_INDENT { width: w } => {
            if isstart {
                let (tsnchars, st, _) = tokens(s, items, 0, (w + nchars, true, w + aind));
                (if st { nchars } else { tsnchars }, st, aind)
            } else {
                s.space(*w);
                let (tsnchars, st, _) = tokens(s, items, 0, (w + nchars, false, w + aind));
                (if st { aind } else { tsnchars }, st, aind)
            }
        }
        BlockType::BT_ABS_INDENT { width: w } => {
            if isstart {
                indented(s, (0, true, *w))
            } else {
                indented(s, (nchars, false, *w))
            }
        }
        BlockType::BT_REL_INDENT { offset: w } => indented(s, (nchars, isstart, aind + w)),
        BlockType::BT_ANCHOR { offset: w } => indented(s, (nchars, isstart, nchars + w)),
        BlockType::BT_ITER { options, .. } => {
            if items.len() == 0 {
                return (nchars, isstart, aind);
            }
            let o = &**options;
            match (&o.separator, o.alignNum, o.wrapWidth) {
                (None, 0, 0) => tokens(s, items, 0, (nchars, isstart, aind)),
                (Some(sep), 0, 0) => {
                    let (mut pos, mut st, a) = tok(s, items.get(0), (nchars, isstart, aind));
                    let mut ai = a;
                    for i in 1..items.len() {
                        (pos, st, ai) = tok(s, &Tok::from_mm(sep), (pos, st, ai));
                        (pos, st, ai) = tok(s, items.get(i), (pos, st, ai));
                    }
                    (pos, st, a)
                }
                (Some(sep), anum, wwidth) => {
                    let (mut pos, mut st, a) = tok(s, items.get(0), (nchars, isstart, aind));
                    let mut ai = a;
                    let mut idx = 1 + o.alignOfset;
                    for i in 1..items.len() {
                        let septok = if anum != 0 && idx > 0 && intMod(idx, anum) == 0 {
                            &o.alignSeparator
                        } else {
                            sep
                        };
                        (pos, st, ai) = tok(s, &Tok::from_mm(septok), (pos, st, ai));
                        if wwidth > 0 && pos >= wwidth {
                            (pos, st, ai) = tok(s, &Tok::from_mm(&o.wrapSeparator), (pos, st, ai));
                        }
                        (pos, st, ai) = tok(s, items.get(i), (pos, st, ai));
                        idx += 1;
                    }
                    (pos, st, a)
                }
                (None, anum, wwidth) => {
                    let (mut pos, mut st, mut ai) = (nchars, isstart, aind);
                    let mut idx = o.alignOfset;
                    for i in 0..items.len() {
                        if anum != 0 && idx > 0 && intMod(idx, anum) == 0 {
                            (pos, st, ai) = tok(s, &Tok::from_mm(&o.alignSeparator), (pos, st, ai));
                            if wwidth > 0 && pos >= wwidth {
                                (pos, st, ai) = tok(s, &Tok::from_mm(&o.wrapSeparator), (pos, st, ai));
                            }
                        } else if wwidth > 0 && pos >= wwidth {
                            (pos, st, ai) = tok(s, &Tok::from_mm(&o.wrapSeparator), (pos, st, ai));
                        }
                        (pos, st, ai) = tok(s, items.get(i), (pos, st, ai));
                        idx += 1;
                    }
                    (pos, st, aind)
                }
            }
        }
    }
}

pub fn textStringBuf(inText: Text) -> Result<()> {
    let Text::Mem(m) = &inText else {
        return Err(trace_fail("-!!!Tpl.textString failed.\n"));
    };
    if !m.stack.is_empty() {
        return Err(trace_fail(
            "-!!!Tpl.textString failed - a non-comlete text was given.\n",
        ));
    }
    Print::with_buf(|buf| {
        tokens(&mut BufSink(buf), &Items::Buf(&m.toks), 0, (0, true, 0));
    });
    Ok(())
}

pub fn strTokText(inStringToken: metamodelica::Ref<StringToken>) -> Text {
    let mut toks = Toks::default();
    toks.push(Tok::from_mm(&inStringToken));
    mem(toks)
}

pub fn textStrTok(inText: Text) -> Result<metamodelica::Ref<StringToken>> {
    match &inText {
        Text::Mem(m) if m.toks.is_empty() => Ok(metamodelica::Ref::new(StringToken::ST_STRING { value: literal!("") })),
        Text::Mem(m) if m.stack.is_empty() => Ok(metamodelica::Ref::new(StringToken::ST_BLOCK {
            tokens: m.toks.to_mm_list(),
            blockType: interned_BT_TEXT(),
        })),
        _ => Err(trace_fail(
            "-!!!Tpl.textStrTok failed - incomplete text was passed to be converted.\n",
        )),
    }
}

pub fn stringText(inString: ArcStr) -> Text {
    let mut toks = Toks::default();
    toks.push(Tok::Str(inString));
    mem(toks)
}

pub fn strTokString(inStringToken: metamodelica::Ref<StringToken>) -> Result<ArcStr> {
    textString(strTokText(inStringToken))
}

// ── FILE_TEXT ────────────────────────────────────────────────────────────────

pub fn redirectToFile(text: Text, fileName: ArcStr) -> Result<Text> {
    let file = File::File(File::noReference())?;
    if Testsuite::isRunning()? {
        System::appendFile(Testsuite::getTempFilesFile()?, arcstr::format!("{fileName}\n"))?;
    }
    File::open(file.clone(), fileName, File::Mode::Write)?;
    // The registry reference keeps the file flushed at exit.
    File::getReference(file.clone());
    let out = Text::File(Rc::new(FileText {
        file,
        state: RefCell::new(FileState {
            nchars: 0,
            aind: 0,
            isstart: true,
            written: 0,
            blocks: Vec::new(),
        }),
    }));
    writeText(out, text)
}

pub fn closeFile(text: Text) -> Result<Text> {
    let Text::File(f) = &text else {
        Error::addInternalError(
            literal!("tokFile got non-file text input"),
            metamodelica::sourceInfo!("Template/Tpl.mo"),
        )?;
        return Err("fail");
    };
    let _ = File::releaseReference(f.file.clone());
    File::flush(&f.file)?;
    Ok(emptyTxt())
}

/// Writes the pending iteration separator, then the token.
fn tokFileText(file: &File::File, st: &mut FileState, t: &Tok, handle: bool) -> Result<()> {
    if handle {
        handleTok(file, st)?;
    }
    let mut sink = FileSink {
        file,
        written: &mut st.written,
        err: None,
    };
    let (nchars, isstart, aind) = tok(&mut sink, t, (st.nchars, st.isstart, st.aind));
    if let Some(e) = sink.err {
        return Err(e);
    }
    st.nchars = nchars;
    st.isstart = isstart;
    st.aind = aind;
    Ok(())
}

fn handleTok(file: &File::File, st: &mut FileState) -> Result<()> {
    let sep = match st.blocks.last_mut() {
        Some(blk) if matches!(&*blk.bt, BlockType::BT_ITER { .. }) => blk.septok.take(),
        _ => None,
    };
    match sep {
        Some(sep) => tokFileText(file, st, &Tok::from_mm(&sep), false),
        None => Ok(()),
    }
}

/// Like ST_STRING or ST_LINE.
fn stringFile(file: &File::File, st: &mut FileState, s: &str, line: bool) -> Result<()> {
    handleTok(file, st)?;
    let nchars = st.nchars;
    if !line {
        if st.isstart {
            st.written += nchars.max(0) as i64;
            File::write_space(file, nchars)?;
            st.isstart = false;
        }
        st.nchars = nchars + s.len() as i32;
    } else {
        if st.isstart {
            st.written += nchars.max(0) as i64;
            File::write_space(file, nchars)?;
        } else {
            st.isstart = true;
        }
        st.nchars = st.aind;
    }
    st.written += s.len() as i64;
    File::write_str(file, s)
}

fn newlineFile(file: &File::File, st: &mut FileState) -> Result<()> {
    st.written += 1;
    File::write_str(file, "\n")?;
    st.nchars = st.aind;
    st.isstart = true;
    Ok(())
}

/// Writes text into a String with the layout rules of Tpl, for templates
/// ported to Rust: the indentation is written before the first text of a
/// line, `soft_nl` does nothing at the start of a text, and an iteration
/// leaves out the items that write nothing.
#[derive(Default)]
pub struct TextWriter {
    pub out: String,
    ind: usize,
    start: bool,
    mark: usize,
    /// For a `buffer`: the start of each line that has begun, so that `put`
    /// can indent the line where the buffer is written.
    begun: Option<Vec<usize>>,
}

impl TextWriter {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(n: usize) -> Self {
        Self {
            out: String::with_capacity(n),
            ind: 0,
            start: true,
            mark: 0,
            begun: None,
        }
    }

    /// A text that is written later with `put`, like a Tpl buffer or `let`:
    /// its lines get the indentation of the place where it is written.
    pub fn buffer() -> Self {
        Self {
            begun: Some(Vec::new()),
            ..Self::new()
        }
    }

    /// Writes a `buffer` (Tpl.writeText).
    pub fn put(&mut self, b: &TextWriter) {
        let s = b.out.as_str();
        let begun = b.begun.as_deref().unwrap_or(&[]);
        let mut next = 0;
        let mut pos = 0;
        loop {
            while next < begun.len() && begun[next] < pos {
                next += 1;
            }
            let end = s[pos..].find('\n').map(|i| pos + i);
            let line_end = end.unwrap_or(s.len());
            if (next < begun.len() && begun[next] == pos) || line_end > pos {
                self.begin();
                self.out.push_str(&s[pos..line_end]);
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

    /// A writer for a text that is written later with `append`, at the
    /// indentation of `self` and at the start of a line if `start`.
    pub fn sub(&self, start: bool) -> Self {
        Self {
            out: String::new(),
            ind: self.ind,
            start,
            mark: 0,
            begun: None,
        }
    }

    pub fn append(&mut self, sub: &TextWriter) {
        if !sub.out.is_empty() {
            self.out.push_str(&sub.out);
            self.start = sub.start;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// Whether a line began at `pos`, which writes nothing at column 0.
    fn begun_at(&self, pos: usize) -> bool {
        self.begun.as_ref().is_some_and(|b| b.last() == Some(&pos))
    }

    /// The position to go back to with `restore`, to drop a text that turns
    /// out to be empty.
    pub fn save(&self) -> (usize, bool) {
        (self.out.len(), self.start)
    }

    pub fn restore(&mut self, (len, start): (usize, bool)) {
        self.out.truncate(len);
        self.start = start;
        if let Some(b) = &mut self.begun {
            while b.last().is_some_and(|&p| p > len || (p == len && start)) {
                b.pop();
            }
        }
    }

    /// Writes the indentation if a line starts here.
    #[inline]
    pub fn begin(&mut self) {
        if self.start {
            self.line_start();
            self.start = false;
        }
    }

    fn line_start(&mut self) {
        if let Some(b) = &mut self.begun {
            b.push(self.out.len());
        }
        self.spaces(self.ind);
    }

    fn spaces(&mut self, mut n: usize) {
        const SPACES: &str = "                                ";
        while n > SPACES.len() {
            self.out.push_str(SPACES);
            n -= SPACES.len();
        }
        self.out.push_str(&SPACES[..n]);
    }

    /// Template text. Each line is indented, also an empty one.
    pub fn lit(&mut self, s: &str) {
        let mut rest = s;
        while let Some(p) = rest.find('\n') {
            if self.start {
                self.line_start();
            }
            self.out.push_str(&rest[..=p]);
            self.start = true;
            rest = &rest[p + 1..];
        }
        if !rest.is_empty() {
            self.begin();
            self.out.push_str(rest);
        }
    }

    /// Tpl.writeStr: the lines are indented, the empty lines are not.
    pub fn s(&mut self, s: &str) {
        if !s.as_bytes().contains(&b'\n') {
            if !s.is_empty() {
                self.begin();
                self.out.push_str(s);
            }
            return;
        }
        let mut rest = s;
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('\n').or_else(|| rest.strip_prefix("\r\n")) {
                self.nl();
                rest = r;
                continue;
            }
            match rest.find('\n') {
                None => {
                    self.begin();
                    self.out.push_str(rest);
                    rest = "";
                }
                Some(p) => {
                    let end = if rest.as_bytes()[p - 1] == b'\r' { p - 1 } else { p };
                    self.begin();
                    self.out.push_str(&rest[..end]);
                    self.nl();
                    rest = &rest[p + 1..];
                }
            }
        }
    }

    pub fn int(&mut self, i: impl Into<i64>) {
        self.begin();
        push_int(&mut self.out, i.into());
    }

    pub fn real(&mut self, r: metamodelica::Real) {
        self.begin();
        self.out.push_str(&metamodelica::realString(r));
    }

    pub fn bool(&mut self, b: bool) {
        self.begin();
        self.out.push_str(if b { "true" } else { "false" });
    }

    /// Util.escapeModelicaStringToXmlString.
    pub fn xml(&mut self, s: &str) {
        if !s.is_empty() {
            self.begin();
            push_xml(&mut self.out, s);
        }
    }

    pub fn nl(&mut self) {
        self.out.push('\n');
        self.start = true;
    }

    pub fn soft_nl(&mut self) {
        if !self.start && self.out.len() > self.mark {
            self.nl();
        }
    }

    /// A text of its own, like a template call: `soft_nl` does nothing
    /// before its first text.
    pub fn text<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let mark = std::mem::replace(&mut self.mark, self.out.len());
        let r = f(self);
        self.mark = mark;
        r
    }

    /// A text indented by `w`. In the middle of a line, `w` spaces are
    /// written before it if it is not empty.
    pub fn indent<R>(&mut self, w: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let pos = self.out.len();
        let mid = !self.start;
        if mid {
            self.spaces(w);
        }
        let mark = std::mem::replace(&mut self.mark, self.out.len());
        self.ind += w;
        let r = f(self);
        self.ind -= w;
        if mid && self.out.len() == self.mark {
            self.out.truncate(pos);
        }
        self.mark = mark;
        r
    }

    /// An iteration with a separator, "\n" for a new line.
    pub fn iter<T>(&mut self, items: impl IntoIterator<Item = T>, sep: &str, mut f: impl FnMut(&mut Self, T)) {
        let _ = self.try_iter_align(items, sep, 0, "", |w, item| {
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
        f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        self.try_iter_align(items, sep, 0, "", f)
    }

    pub fn try_lines<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        self.try_iter_align(items, "\n", 0, "", f)
    }

    /// An iteration with the `empty` option: an item that writes nothing is
    /// kept, as an empty string after its separator.
    pub fn try_iter_empty<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        sep: &str,
        mut f: impl FnMut(&mut Self, T) -> Result<()>,
    ) -> Result<()> {
        let mark = self.mark;
        let mut first = true;
        for item in items {
            if !first {
                match sep {
                    "\n" => self.nl(),
                    "" => self.begin(),
                    s => self.lit(s),
                }
            }
            first = false;
            self.mark = self.out.len();
            let res = f(self, item);
            if self.out.len() == self.mark {
                self.begin();
            }
            if res.is_err() {
                self.mark = mark;
                return res;
            }
        }
        self.mark = mark;
        Ok(())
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
        let mark = self.mark;
        let mut kept = 0;
        for item in items {
            let (len, start) = (self.out.len(), self.start);
            let mut sep_begun = false;
            if kept > 0 {
                match if align > 0 && kept % align == 0 { align_sep } else { sep } {
                    "\n" => self.nl(),
                    "" => {
                        sep_begun = self.start;
                        self.begin();
                    }
                    s => self.lit(s),
                }
            }
            self.mark = self.out.len();
            let res = f(self, item);
            if self.out.len() == self.mark && (sep_begun || !self.begun_at(self.mark)) {
                self.restore((len, start));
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
