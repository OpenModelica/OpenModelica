//! `initializeDataStruc` and the flat `SimData` the shared driver addresses.
//!
//! The driver reads and writes the model through one byte-addressed block whose
//! offsets a [`Layout`] describes -- the wasm-jit runtime's linear memory. A C
//! model has no such block: its variables live in the arrays `DATA` points at.
//! So this module allocates those arrays the way `model_help.c` does, and then
//! builds a *region map* from the layout's address space onto them. Reading
//! `sim_data + layout.pre_real_off + 8*i` reaches `simulationInfo->realVarsPre[i]`
//! with no copying; where the two ABIs lay a value out differently the map
//! converts, and the regions C has no home for (the driver's own scratch) fall
//! through to a buffer this module owns.

use core::ffi::{c_int, c_long, c_uint, c_ulong, c_void};

use openmodelica_sim_meta::{Layout, REAL_OFF};

use crate::abi::*;
use crate::model_data::calloc;

/// C's `SIZERINGBUFFER`.
pub(crate) const RING: usize = 3;

/// Bytes past `Layout::total` this runtime adds to the flat address space, for the
/// slots the shared driver addresses as memory but the wasm layout keeps in the
/// runtime module rather than in `SimData`: the evaluation context
/// ([`CONTEXT_OFF`]), the error-stage pair ([`ERR_STAGE_OFF`]), and after them the
/// per-model windows [`Extra`] describes.
pub const RT_EXTRA: u32 = 16;

/// Offset of C's `simulationInfo->currentContext` in that space, relative to
/// `Layout::total`. `setContext` is one store, so the driver marks a Jacobian
/// assembly without a call.
pub const CONTEXT_OFF: u32 = 0;

/// The driver's `[stage, hit]` i32 pair (`SimEngine::error_stage_addr`), which has
/// no C counterpart: `CEngine::publish` projects the stage onto
/// `threadData->currentErrorStage` and `simulationInfo->noThrowAsserts`, and a model
/// error absorbed under it raises `hit`. Driver-owned memory, so no region maps it.
pub const ERR_STAGE_OFF: u32 = 8;

/// C's function and profile-block clocks, the ones the driver's profiler reads.
pub fn prof_clocks(md: &MODEL_DATA) -> u32 {
    (md.modelDataXml.nFunctions + md.modelDataXml.nProfileBlocks).max(0) as u32
}

/// Absolute flat addresses for the arrays a C model keeps *beside* its variables,
/// where a wasm model writes the variables themselves. [`build_regions`] maps C's
/// arrays onto them.
#[derive(Clone, Copy)]
pub struct Extra {
    /// `simulationInfo->inputVars` / `outputVars` (`-l`).
    pub input_vars: u32,
    pub output_vars: u32,
    /// `datainputVars` / `setcVars` / `setbVars` (`-reconcile*`).
    pub recon_in: u32,
    pub recon_setc: u32,
    pub recon_setb: u32,
    /// Where `reconJacF` / `reconJacH` leave their finished matrix.
    pub recon_jac_f: u32,
    pub recon_jac_h: u32,
    /// `INDEX_JAC_{B,C,D}`'s seeds then results.
    pub opt_jac: [u32; 3],
    /// JAC_A's adjoint: seeds, results, then temporaries.
    pub jac_adj: u32,
    /// The seeds then results of `FMIDER` and `FMIDERINIT`.
    pub fmi_der: [u32; 2],
    /// One past the last of them.
    pub end: u32,
}

pub fn extra(layout: &Layout, md: &MODEL_DATA) -> Extra {
    let mut at = layout.total + RT_EXTRA;
    let mut take = |bytes: u32| {
        let off = at;
        at += bytes;
        off
    };
    let n = |v: c_long| v.max(0) as u32;
    let (jac_f, jac_h) = crate::datarecon::jac_words();
    let opt = crate::optimization::opt_jac_words();
    let e = Extra {
        input_vars: take(n(md.nInputVars) * 8),
        output_vars: take(n(md.nOutputVars) * 8),
        recon_in: take(n(md.ndataReconVars) * 8),
        recon_setc: take(n(md.nSetcVars) * 8),
        recon_setb: take(n(md.nSetbVars) * 8),
        recon_jac_f: take(jac_f * 8),
        recon_jac_h: take(jac_h * 8),
        opt_jac: opt.map(|w| take(w * 8)),
        jac_adj: take(JAC_ADJ_WORDS.load(core::sync::atomic::Ordering::Relaxed) * 8),
        fmi_der: crate::fmi_der::words().map(|w| take(w * 8)),
        end: 0,
    };
    Extra { end: at, ..e }
}

/// How a stretch of the flat address space is stored on the C side.
#[derive(Clone, Copy)]
enum Backing {
    /// Byte-for-byte the same; `base` is the native start of the region.
    Direct(*mut u8),
    /// `SAMPLE_INFO[i].start` / `.interval` behind flat `(f64, f64)` pairs.
    Samples(*mut SAMPLE_INFO),
    /// `BASECLOCK_DATA[i]` / `SUBCLOCK_DATA[i]` behind the driver's flat blocks:
    /// the same fields in a different order, with C's `stats` nested.
    BaseClocks(*mut BASECLOCK_DATA),
    SubClocks(*mut SUBCLOCK_DATA),
    /// One `f64` per 8-byte slot: the real `start` attributes, which C keeps per
    /// variable in `attribute.start`, reached through `realVarsReverseIndex`.
    /// Looked up on each access, as the generated code may reallocate the array.
    /// An attribute holding a single value (`each`) reads it for every element and
    /// grows to one value per element on the first write.
    RealStart(*mut STATIC_REAL_DATA, *const array_index_t),
    /// No C counterpart (a `modelica_string` / external-object handle, which the
    /// numeric driver never interprets): reads zero, writes are dropped.
    Opaque,
}

struct Region {
    start: u32,
    end: u32,
    backing: Backing,
}

/// Everything one run needs: the C structures, the layout over them, and the
/// buffer backing the parts of that layout C does not store.
pub struct RtData {
    pub data: *mut DATA,
    pub thread_data: *mut threadData_t,
    pub layout: Layout,
    /// The driver's own regions (scratch, attribute mirrors, flags C has no field
    /// for), at their layout offsets so a lookup miss can index straight in.
    owned: Vec<u8>,
    /// Flat address of the `+profiling` clock records (`CEngine::prof_row` /
    /// `prof_dump`), past [`Extra`], sized for the model's function and block clocks.
    pub prof_off: u32,
    regions: Vec<Region>,
    /// Per 4-byte slot of the flat address space: which run of `plain` serves it.
    /// The runs are the regions and the gaps between them, so a span whose first
    /// and last slot name the same run lies in one backing.
    slots: Vec<u16>,
    /// Per run: the host address of flat address 0 for a `Direct` region or a gap
    /// of `owned`, 0 for a backing that converts.
    plain: Vec<usize>,
    map: Option<openmodelica_sim_meta::driver::DirectMap>,
    pub fmi_der: crate::fmi_der::Jacs,
    #[cfg(feature = "fmi")]
    _run_state: Box<crate::support::RunState>,
}

impl Drop for RtData {
    fn drop(&mut self) {
        crate::fmi_der::free_all(&mut self.fmi_der);
    }
}

// The runtime is single-threaded; the pointers are the run's own C structures.
unsafe impl Send for RtData {}
unsafe impl Sync for RtData {}

/// Where flat byte `off` of the base-clock region lives inside `BASECLOCK_DATA`,
/// and how wide it is. `None` is the block's tail padding.
fn base_clock_field(base: *mut BASECLOCK_DATA, off: usize) -> Option<(*mut u8, usize)> {
    use openmodelica_sim_meta::clock_field as f;
    let c = unsafe { &mut *base.add(off / openmodelica_sim_meta::BASECLOCK_BYTES as usize) };
    match (off % openmodelica_sim_meta::BASECLOCK_BYTES as usize) as u32 {
        f::INTERVAL => Some((&raw mut c.interval as *mut u8, 8)),
        f::PREV_INTERVAL => Some((&raw mut c.stats.previousInterval as *mut u8, 8)),
        f::LAST_ACTIVATION => Some((&raw mut c.stats.lastActivationTime as *mut u8, 8)),
        f::COUNT => Some((&raw mut c.stats.count as *mut u8, 4)),
        f::INTERVAL_COUNTER => Some((&raw mut c.intervalCounter as *mut u8, 4)),
        f::RESOLUTION => Some((&raw mut c.resolution as *mut u8, 4)),
        _ => None,
    }
}

/// [`base_clock_field`] for `SUBCLOCK_DATA`, whose block is only the `CLOCK_STATS`.
fn sub_clock_field(base: *mut SUBCLOCK_DATA, off: usize) -> Option<(*mut u8, usize)> {
    use openmodelica_sim_meta::clock_field as f;
    let c = unsafe { &mut *base.add(off / openmodelica_sim_meta::SUBCLOCK_BYTES as usize) };
    match (off % openmodelica_sim_meta::SUBCLOCK_BYTES as usize) as u32 {
        f::SUB_PREV_INTERVAL => Some((&raw mut c.stats.previousInterval as *mut u8, 8)),
        f::SUB_LAST_ACTIVATION => Some((&raw mut c.stats.lastActivationTime as *mut u8, 8)),
        f::SUB_COUNT => Some((&raw mut c.stats.count as *mut u8, 4)),
        _ => None,
    }
}

/// Move `len` bytes between `buf` and the clock fields at flat offset `off`, one
/// named field at a time. Padding reads zero and is not written.
fn clock_io(
    buf: *mut u8,
    len: usize,
    off: u32,
    reading: bool,
    field: impl Fn(usize) -> Option<(*mut u8, usize)>,
) -> Result<(), &'static str> {
    let (mut at, mut done) = (off as usize, 0usize);
    while done < len {
        let (p, w) = match field(at) {
            Some(v) => v,
            None => {
                if reading && done + 4 <= len {
                    unsafe { core::ptr::write_bytes(buf.add(done), 0, 4) };
                }
                at += 4;
                done += 4;
                continue;
            }
        };
        if done + w > len {
            return Err("SimData clock access is not a whole clock field");
        }
        let b = unsafe { buf.add(done) };
        unsafe {
            if reading {
                core::ptr::copy_nonoverlapping(p, b, w);
            } else {
                core::ptr::copy_nonoverlapping(b, p, w);
            }
        }
        at += w;
        done += w;
    }
    Ok(())
}

/// `memcpy` without the call for the widths of a scalar.
#[inline(always)]
unsafe fn move_bytes(src: *const u8, dst: *mut u8, len: usize) {
    unsafe {
        match len {
            8 => dst.cast::<u64>().write_unaligned(src.cast::<u64>().read_unaligned()),
            4 => dst.cast::<u32>().write_unaligned(src.cast::<u32>().read_unaligned()),
            _ => core::ptr::copy_nonoverlapping(src, dst, len),
        }
    }
}

impl RtData {
    /// The host bytes behind `[addr, addr + len)` when one plain backing holds
    /// them all.
    #[inline(always)]
    fn plain_ptr(&self, addr: u32, len: usize) -> Option<*mut u8> {
        let first = (addr / 4) as usize;
        let last = (addr as usize + len.max(1) - 1) / 4;
        let k = *self.slots.get(first)?;
        if *self.slots.get(last)? != k {
            return None;
        }
        match self.plain[k as usize] {
            0 => None,
            base => Some(base.wrapping_add(addr as usize) as *mut u8),
        }
    }

    /// The region `addr` falls in and its offset within it; `None` means the
    /// address belongs to the driver's own buffer.
    #[inline]
    fn find(&self, addr: u32) -> Option<(&Region, u32)> {
        let ix = self.regions.partition_point(|r| r.end <= addr);
        let r = self.regions.get(ix)?;
        (addr >= r.start).then(|| (r, addr - r.start))
    }

    /// Where the part of `[addr, end)` that one backing serves ends: a span may
    /// run across regions (an FMU state is the whole layout).
    fn piece_end(&self, addr: u32, end: u32) -> u32 {
        let ix = self.regions.partition_point(|r| r.end <= addr);
        match self.regions.get(ix) {
            Some(r) if addr >= r.start => end.min(r.end),
            Some(r) => end.min(r.start),
            None => end,
        }
    }

    /// The native bytes behind `[addr, addr + len)` when they are stored as the
    /// layout has them, in one piece.
    fn span(&mut self, addr: u32, len: usize) -> Option<*mut u8> {
        if let Some(p) = self.plain_ptr(addr, len) {
            return Some(p);
        }
        let end = addr as usize + len;
        match self.find(addr) {
            None => self.owned.get_mut(addr as usize..end).map(|s| s.as_mut_ptr()),
            Some((r, off)) => match r.backing {
                Backing::Direct(base) if end <= r.end as usize => Some(unsafe { base.add(off as usize) }),
                _ => None,
            },
        }
    }

    /// Copy `len` bytes from flat address `from` to `to`: one `memmove` when both
    /// sides are plain, else through [`RtData::read`] and [`RtData::write`].
    pub fn copy(&mut self, from: u32, to: u32, len: usize) -> Result<(), &'static str> {
        if let (Some(src), Some(dst)) = (self.span(from, len), self.span(to, len)) {
            unsafe { core::ptr::copy(src, dst, len) };
            return Ok(());
        }
        let mut buf = vec![0u8; len];
        self.read(from, &mut buf)?;
        self.write(to, &buf)
    }

    /// The slot tables, for the driver to reach plain memory without a call.
    pub fn direct_map(&self) -> Option<&openmodelica_sim_meta::driver::DirectMap> {
        self.map.as_ref()
    }

    /// The host address of `[addr, addr + len)` when one plain backing holds it.
    #[inline(always)]
    pub fn host_ptr(&self, addr: u32, len: usize) -> Option<*mut u8> {
        self.plain_ptr(addr, len)
    }

    /// Read `buf.len()` bytes at flat address `addr`, converting on the way where
    /// the backing's width differs from the layout's.
    #[inline(always)]
    pub fn read(&self, addr: u32, buf: &mut [u8]) -> Result<(), &'static str> {
        if let Some(p) = self.plain_ptr(addr, buf.len()) {
            unsafe { move_bytes(p, buf.as_mut_ptr(), buf.len()) };
            return Ok(());
        }
        self.read_slow(addr, buf)
    }

    #[cold]
    #[inline(never)]
    fn read_slow(&self, addr: u32, buf: &mut [u8]) -> Result<(), &'static str> {
        let end = addr + buf.len() as u32;
        let cut = self.piece_end(addr, end);
        if cut < end {
            let (head, tail) = buf.split_at_mut((cut - addr) as usize);
            self.read(addr, head)?;
            return self.read(cut, tail);
        }
        match self.find(addr) {
            None => {
                let end = addr as usize + buf.len();
                let src = self.owned.get(addr as usize..end).ok_or("SimData read out of range")?;
                buf.copy_from_slice(src);
                Ok(())
            }
            Some((r, off)) => match r.backing {
                Backing::Direct(base) => {
                    unsafe { core::ptr::copy_nonoverlapping(base.add(off as usize), buf.as_mut_ptr(), buf.len()) };
                    Ok(())
                }
                Backing::Samples(base) => {
                    if buf.len() % 8 != 0 || off % 8 != 0 {
                        return Err("SimData sample read is not a whole number of 8-byte slots");
                    }
                    for (k, out) in buf.chunks_exact_mut(8).enumerate() {
                        let slot = off as usize + k * 8;
                        let s = unsafe { &*base.add(slot / 16) };
                        let v = if slot % 16 == 0 { s.start } else { s.interval };
                        out.copy_from_slice(&v.to_ne_bytes());
                    }
                    Ok(())
                }
                Backing::BaseClocks(base) => {
                    clock_io(buf.as_mut_ptr(), buf.len(), off, true, |o| base_clock_field(base, o))
                }
                Backing::SubClocks(base) => {
                    clock_io(buf.as_mut_ptr(), buf.len(), off, true, |o| sub_clock_field(base, o))
                }
                Backing::RealStart(vars, rev) => {
                    if buf.len() % 8 != 0 || off % 8 != 0 {
                        return Err("SimData start read is not a whole number of 8-byte slots");
                    }
                    for (k, out) in buf.chunks_exact_mut(8).enumerate() {
                        let ix = unsafe { &*rev.add(off as usize / 8 + k) };
                        let v = unsafe { &*vars.add(ix.array_idx) }
                            .attribute
                            .start
                            .real_at(ix.dim_idx, 0.0);
                        out.copy_from_slice(&v.to_ne_bytes());
                    }
                    Ok(())
                }
                Backing::Opaque => {
                    buf.fill(0);
                    Ok(())
                }
            },
        }
    }

    /// [`RtData::read`]'s counterpart.
    #[inline(always)]
    pub fn write(&mut self, addr: u32, buf: &[u8]) -> Result<(), &'static str> {
        if let Some(p) = self.plain_ptr(addr, buf.len()) {
            unsafe { move_bytes(buf.as_ptr(), p, buf.len()) };
            return Ok(());
        }
        self.write_slow(addr, buf)
    }

    #[cold]
    #[inline(never)]
    fn write_slow(&mut self, addr: u32, buf: &[u8]) -> Result<(), &'static str> {
        let end = addr + buf.len() as u32;
        let cut = self.piece_end(addr, end);
        if cut < end {
            let (head, tail) = buf.split_at((cut - addr) as usize);
            self.write(addr, head)?;
            return self.write(cut, tail);
        }
        let found = self.find(addr).map(|(r, off)| (r.backing, off));
        match found {
            None => {
                let end = addr as usize + buf.len();
                let dst = self
                    .owned
                    .get_mut(addr as usize..end)
                    .ok_or("SimData write out of range")?;
                dst.copy_from_slice(buf);
                Ok(())
            }
            Some((backing, off)) => match backing {
                Backing::Direct(base) => {
                    unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), base.add(off as usize), buf.len()) };
                    Ok(())
                }
                Backing::Samples(base) => {
                    if buf.len() % 8 != 0 || off % 8 != 0 {
                        return Err("SimData sample write is not a whole number of 8-byte slots");
                    }
                    for (k, src) in buf.chunks_exact(8).enumerate() {
                        let slot = off as usize + k * 8;
                        let s = unsafe { &mut *base.add(slot / 16) };
                        let v = f64::from_ne_bytes(src.try_into().unwrap());
                        if slot % 16 == 0 { s.start = v } else { s.interval = v }
                    }
                    Ok(())
                }
                Backing::BaseClocks(base) => clock_io(buf.as_ptr() as *mut u8, buf.len(), off, false, |o| {
                    base_clock_field(base, o)
                }),
                Backing::SubClocks(base) => clock_io(buf.as_ptr() as *mut u8, buf.len(), off, false, |o| {
                    sub_clock_field(base, o)
                }),
                Backing::RealStart(vars, rev) => {
                    if buf.len() % 8 != 0 || off % 8 != 0 {
                        return Err("SimData start write is not a whole number of 8-byte slots");
                    }
                    for (k, src) in buf.chunks_exact(8).enumerate() {
                        let ix = unsafe { &*rev.add(off as usize / 8 + k) };
                        let v = unsafe { &mut *vars.add(ix.array_idx) };
                        let n = v.dimension.scalar_length;
                        if v.attribute.start.n_elements() != n {
                            unsafe { crate::model_data::real_array_ensure_size(&mut v.attribute.start, n as c_int) };
                        }
                        if ix.dim_idx < v.attribute.start.n_elements() {
                            let data = v.attribute.start.data as *mut f64;
                            unsafe { *data.add(ix.dim_idx) = f64::from_ne_bytes(src.try_into().unwrap()) };
                        }
                    }
                    Ok(())
                }
                Backing::Opaque => Ok(()),
            },
        }
    }

    // The C structures outlive the run and are reached through raw pointers, so
    // these do not borrow `self` -- the region map writes through them freely.
    pub fn model(&self) -> &'static MODEL_DATA {
        unsafe { &*(*self.data).modelData }
    }
    pub fn info(&self) -> &'static mut SIMULATION_INFO {
        unsafe { &mut *(*self.data).simulationInfo }
    }
    pub fn callbacks(&self) -> &'static OpenModelicaGeneratedFunctionCallbacks {
        unsafe { &*(*self.data).callback }
    }
    pub fn local(&self, i: usize) -> &'static mut SIMULATION_DATA {
        unsafe { &mut **(*self.data).localData.add(i) }
    }
}

/// A `modelica_string` array the collector scans: the Strings a model builds are
/// GC-allocated by libOpenModelicaRuntimeC, and an array from plain `calloc`
/// keeps none of them alive.
fn string_roots(n: usize) -> *mut modelica_string {
    let bytes = n.max(1) * core::mem::size_of::<modelica_string>();
    let p = unsafe { omc_alloc_interface.malloc_uncollectable.expect("omc_alloc_interface")(bytes) };
    assert!(!p.is_null(), "out of memory allocating String variables");
    unsafe { core::ptr::write_bytes(p as *mut u8, 0, bytes) };
    p as *mut modelica_string
}

/// C's `initializeDataStruc`, the systems' own allocation and the region map, in
/// the order a simulation executable wants them. An FMU asks for the three
/// separately, because the importer sets the parameters in between; see
/// `src/fmi.rs`.
pub fn initialize(data: *mut DATA, thread_data: *mut threadData_t) -> Option<RtData> {
    initialize_data_struc(data, thread_data);
    if crate::support::raised(thread_data) {
        return None;
    }
    // The sizes of the resizable Jacobians of the systems are the values of
    // structural parameters (possibly changed with -override), like in build_rt.
    {
        let md: &mut MODEL_DATA = unsafe { &mut *(*data).modelData };
        let si: &mut SIMULATION_INFO = unsafe { &mut *(*data).simulationInfo };
        crate::fmi::setAllParamsToStart(si, md);
    }
    initialize_systems(data, thread_data);
    if let Some(list) = openmodelica_sim_meta::simflags::with_flags(|f| f.lv_system.clone()) {
        set_lv_systems(data, thread_data, &list);
    }
    if crate::support::raised(thread_data) {
        return None;
    }
    Some(build_rt(data, thread_data))
}

/// C's `setLVSystems`: only the systems `-lv_system` lists log.
fn set_lv_systems(data: *mut DATA, thread_data: *mut threadData_t, list: &str) {
    let md = unsafe { &*(*data).modelData };
    let si = unsafe { &mut *(*data).simulationInfo };
    let mixed = (0..md.nMixedSystems as usize).map(|i| unsafe { &mut (*si.mixedSystemData.add(i)).logActive });
    let mixed_ix = (0..md.nMixedSystems as usize).map(|i| unsafe { (*si.mixedSystemData.add(i)).equationIndex });
    let linear = (0..md.nLinearSystems as usize).map(|i| unsafe { &mut (*si.linearSystemData.add(i)).logActive });
    let linear_ix = (0..md.nLinearSystems as usize).map(|i| unsafe { (*si.linearSystemData.add(i)).equationIndex });
    let nonlinear =
        (0..md.nNonLinearSystems as usize).map(|i| unsafe { &mut (*si.nonlinearSystemData.add(i)).logActive });
    let nonlinear_ix =
        (0..md.nNonLinearSystems as usize).map(|i| unsafe { (*si.nonlinearSystemData.add(i)).equationIndex });
    let systems: Vec<(&mut modelica_boolean, i64)> = mixed
        .zip(mixed_ix)
        .chain(linear.zip(linear_ix))
        .chain(nonlinear.zip(nonlinear_ix))
        .map(|(active, ix)| (active, ix as i64))
        .collect();
    let n = systems.iter().map(|(_, ix)| *ix).max().unwrap_or(0).max(0);
    let mut wanted = vec![false; n as usize + 1];
    for item in list.split(',') {
        // `strtol`: the leading digits, 0 without any.
        let item = item.trim_start();
        let end = item
            .char_indices()
            .find(|&(k, c)| !(c.is_ascii_digit() || (k == 0 && (c == '-' || c == '+'))))
            .map_or(item.len(), |(k, _)| k);
        let i: i64 = item[..end].parse().unwrap_or(0);
        if i > n {
            crate::raise(thread_data, &format!("setLVSystems: {i} is not a valid equation index"));
            return;
        }
        if i >= 0 {
            wanted[i as usize] = true;
        }
    }
    for (active, ix) in systems {
        let hit = ix >= 0 && core::mem::take(&mut wanted[ix as usize]);
        *active = hit as modelica_boolean;
    }
    if let Some(i) = wanted.iter().position(|&w| w) {
        crate::raise(
            thread_data,
            &format!("setLVSystems: {i} is not a valid equation index."),
        );
    }
}

/// C's `initializeDataStruc`: allocate every array `DATA` points at. The values
/// behind them are still the model's start attributes; nothing here evaluates an
/// equation.
pub fn initialize_data_struc(data: *mut DATA, thread_data: *mut threadData_t) {
    let md: &mut MODEL_DATA = unsafe { &mut *(*data).modelData };
    let si: &mut SIMULATION_INFO = unsafe { &mut *(*data).simulationInfo };

    // The size parameters of derived dimensions (N-1) need the start values, which
    // already hold the -override values, and are needed for the sizes.
    if let Some(f) = unsafe { (*(*data).callback).updateStructuralParameters } {
        unsafe { f(data, thread_data) };
    }
    array_index_maps(md, si);

    md.nStates = unsafe { *si.realVarsIndex.add(md.nStatesArray as usize) } as c_long;
    md.nVariablesReal = unsafe { *si.realVarsIndex.add(md.nVariablesRealArray as usize) } as c_long;
    md.nVariablesInteger = unsafe { *si.integerVarsIndex.add(md.nVariablesIntegerArray as usize) } as c_long;
    md.nVariablesBoolean = unsafe { *si.booleanVarsIndex.add(md.nVariablesBooleanArray as usize) } as c_long;
    md.nVariablesString = unsafe { *si.stringVarsIndex.add(md.nVariablesStringArray as usize) } as c_long;
    md.nParametersReal = unsafe { *si.realParamsIndex.add(md.nParametersRealArray as usize) } as c_long;
    md.nParametersInteger = unsafe { *si.integerParamsIndex.add(md.nParametersIntegerArray as usize) } as c_long;
    md.nParametersBoolean = unsafe { *si.booleanParamsIndex.add(md.nParametersBooleanArray as usize) } as c_long;
    md.nParametersString = unsafe { *si.stringParamsIndex.add(md.nParametersStringArray as usize) } as c_long;
    md.nAliasReal = md.nAliasRealArray;
    md.nAliasInteger = md.nAliasIntegerArray;
    md.nAliasBoolean = md.nAliasBooleanArray;
    md.nAliasString = md.nAliasStringArray;

    md.dag = core::ptr::null_mut();
    si.evalSelection = core::ptr::null_mut();

    let n_real = md.nVariablesReal as usize;
    let n_int = md.nVariablesInteger as usize;
    let n_bool = md.nVariablesBoolean as usize;
    let n_str = md.nVariablesString as usize;
    let n_states = md.nStates as usize;

    // The ring buffer, whose entries the C runtime rotates. The driver keeps the
    // previous accepted point itself (`old_real_off` is `localData[1]`), so the
    // entries stay put and only their contents change.
    let local: *mut *mut SIMULATION_DATA = calloc(RING);
    for i in 0..RING {
        let sd: *mut SIMULATION_DATA = calloc(1);
        unsafe {
            (*sd).timeValue = si.startTime;
            (*sd).realVars = calloc(n_real.max(1));
            (*sd).integerVars = calloc(n_int.max(1));
            (*sd).booleanVars = calloc(n_bool.max(1));
            (*sd).stringVars = string_roots(n_str);
            *local.add(i) = sd;
        }
    }
    unsafe { (*data).localData = local };
    unsafe { (*data).simulationData = core::ptr::null_mut() };

    md.samplesInfo = calloc(md.nSamples as usize);
    si.nextSampleEvent = si.startTime;
    si.nextSampleTimes = calloc(md.nSamples as usize);
    si.samples = calloc(md.nSamples as usize);

    si.baseClocks = if md.nBaseClocks > 0 {
        calloc(md.nBaseClocks as usize)
    } else {
        core::ptr::null_mut()
    };
    si.intvlTimers = core::ptr::null_mut();
    // A `crate::spatial` state, allocated by `functionInitSpatialDistribution`.
    si.spatialDistributionData = core::ptr::null_mut();

    // The defaults `initializeDataStruc` installs; the command line may replace
    // them (`-nls`, `-ls`, ...).
    si.nlsMethod = NLS_MIXED;
    si.nlsLinearSolver = NLS_LS_DEFAULT;
    si.lsMethod = LS_DEFAULT;
    si.lssMethod = LSS_DEFAULT;
    si.mixedMethod = MIXED_SEARCH;
    si.newtonStrategy = NEWTON_DAMPED2;
    si.nlsCsvInfomation = 0;
    si.currentContext = crate::systems::CONTEXT_ALGEBRAIC;
    si.jacobianEvals = md.nStates as c_int;

    let n_zc = md.nZeroCrossings as usize;
    let n_rel = md.nRelations as usize;
    si.zeroCrossings = calloc(n_zc.max(1));
    si.zeroCrossingsPre = calloc(n_zc.max(1));
    si.zeroCrossingsBackup = calloc(n_zc.max(1));
    si.relations = calloc(n_rel.max(1));
    si.relationsPre = calloc(n_rel.max(1));
    si.storedRelations = calloc(n_rel.max(1));
    si.relationsSettled = calloc(n_rel.max(1));
    si.relationsOutside = calloc(n_rel.max(1));
    for i in 0..n_rel {
        unsafe {
            *si.relationsSettled.add(i) = -1;
            *si.relationsOutside.add(i) = -1;
        }
    }
    si.markRelationsOutside = 0;
    si.mathEventsValuePre = calloc((md.nMathEvents as usize).max(1));
    si.zeroCrossingIndex = calloc(n_zc.max(1));
    for i in 0..n_zc {
        unsafe { *si.zeroCrossingIndex.add(i) = i as c_long };
    }
    si.states_left = calloc(n_states.max(1));
    si.states_right = calloc(n_states.max(1));

    si.realVarsOld = calloc(n_real.max(1));
    si.integerVarsOld = calloc(n_int.max(1));
    si.booleanVarsOld = calloc(n_bool.max(1));
    si.stringVarsOld = string_roots(n_str);
    si.realVarsPre = calloc(n_real.max(1));
    si.integerVarsPre = calloc(n_int.max(1));
    si.booleanVarsPre = calloc(n_bool.max(1));
    si.stringVarsPre = string_roots(n_str);

    si.realParameter = calloc((md.nParametersReal as usize).max(1));
    si.integerParameter = calloc((md.nParametersInteger as usize).max(1));
    si.booleanParameter = calloc((md.nParametersBoolean as usize).max(1));
    si.stringParameter = string_roots(md.nParametersString as usize);

    si.inputVars = calloc((md.nInputVars as usize).max(1));
    si.outputVars = calloc((md.nOutputVars as usize).max(1));
    si.setcVars = calloc((md.nSetcVars as usize).max(1));
    si.datainputVars = calloc((md.ndataReconVars as usize).max(1));
    si.setbVars = calloc((md.nSetbVars as usize).max(1));

    let cb = unsafe { &*(*data).callback };
    if md.nMixedSystems > 0 {
        si.mixedSystemData = calloc(md.nMixedSystems as usize);
        if let Some(f) = cb.initialMixedSystem {
            unsafe { f(md.nMixedSystems as c_int, si.mixedSystemData) };
        }
    }
    if md.nLinearSystems > 0 {
        si.linearSystemData = calloc(md.nLinearSystems as usize);
        crate::support::linear_systems_from_init_file(data, thread_data);
    }
    if md.nNonLinearSystems > 0 {
        si.nonlinearSystemData = calloc(md.nNonLinearSystems as usize);
        crate::support::nonlinear_systems_from_init_file(data, thread_data);
    }
    if md.nStateSets > 0 {
        si.stateSetData = calloc(md.nStateSets as usize);
        if let Some(f) = cb.initializeStateSets {
            unsafe { f(md.nStateSets as c_int, si.stateSetData, data) };
        }
    }
    si.daeModeData = calloc(1);
    if let Some(f) = cb.initializeDAEmodeData {
        unsafe { f(data, si.daeModeData) };
    }
    si.analyticJacobians = calloc((md.nJacobians as usize).max(1));
    si.extObjs = calloc((md.nExtObjs as usize).max(1));
    si.workerSolveFlags = core::ptr::null_mut();

    si.chatteringInfo.numEventLimit = 1000;
    si.chatteringInfo.lastTimes = calloc(si.chatteringInfo.numEventLimit as usize);
    si.chatteringInfo.currentIndex = 0;
    si.chatteringInfo.stateEventsInARow = 0;
    si.chatteringInfo.messageEmitted = 0;

    si.callStatistics.functionODE = 0;
    si.callStatistics.updateDiscreteSystem = 0;
    si.callStatistics.functionZeroCrossingsEquations = 0;
    si.callStatistics.functionZeroCrossings = 0;
    si.callStatistics.functionEvalDAE = 0;
    si.callStatistics.functionAlgebraics = 0;

    si.lambda = 1.0;
    si.skipStartEquations = 0;
    si.terminal = 0;
    si.initial = 0;
    si.sampleActivated = 0;
    // The switches the generated equations branch on. The generated `main` leaves
    // `SIMULATION_INFO` on its stack uninitialised, so anything read before it is
    // written is whatever was there -- `noThrowAsserts` in particular turns every
    // failed `assert` into a silent note.
    si.solveContinuous = 0;
    si.noThrowDivZero = 0;
    si.noThrowAsserts = 0;
    si.needToReThrow = 0;
    si.discreteStateChanged = 0;
    si.discreteCall = 0;
    si.needToIterate = 0;
    si.simulationSuccess = 0;
    si.maxWarnDisplays = openmodelica_sim_meta::simflags::with_flags(|f| f.max_warn.unwrap_or(3)) as c_ulong;
    si.solverSteps = 0.0;
    si.homotopySteps = 0;
    si.currentJacobianEval = 0;
    si.currentContextOld = si.currentContext;
    si.timeValueOld = si.startTime;
    si.backupSolverData = core::ptr::null_mut();
    si.sensitivityMatrix = core::ptr::null_mut();
    si.sensitivityParList = core::ptr::null_mut();
    si.delayStructure = core::ptr::null_mut();
    si.delayEvents = core::ptr::null_mut();
    si.external_input.active = 0;
    si.external_input.u = core::ptr::null_mut();
    si.external_input.t = core::ptr::null_mut();
    si.external_input.N = 0;
    si.external_input.n = 0;
    si.external_input.i = 0;

    // `-ls`/`-lss`/`-nls` before the systems are allocated: the choice of a sparse
    // or a dense solver is made there, as C's `readFlag`s precede its `initialize*`.
    openmodelica_sim_meta::simflags::with_flags(|f| crate::systems::apply_solver_flags(si, f));
}

fn free<T>(p: &mut *mut T) {
    unsafe { libc::free(core::mem::replace(p, core::ptr::null_mut()) as *mut c_void) };
}

#[cfg(feature = "fmi")]
unsafe extern "C" {
    fn omc_rc_release(obj: *mut c_void);
    fn omc_array_release(a: *mut base_array_t);
    fn omc_string_array_release(a: *mut base_array_t);
    fn omc_assert_warnings_free(threadData: *mut threadData_t);
    fn freeVarInfo(info: *mut VAR_INFO);
}

#[cfg(feature = "fmi")]
fn free_string_roots(p: &mut *mut modelica_string, n: c_long) {
    let q = core::mem::replace(p, core::ptr::null_mut());
    if !q.is_null() {
        unsafe {
            crate::model_data::string_slots_release(q, n.max(0) as usize);
            omc_alloc_interface.free_uncollectable.expect("omc_alloc_interface")(q as *mut c_void);
        }
    }
}

#[cfg(feature = "fmi")]
fn release_string(s: &mut modelica_string) {
    unsafe { omc_rc_release(core::mem::replace(s, core::ptr::null_mut())) };
}

#[cfg(feature = "fmi")]
fn each<T>(p: *mut T, n: c_long, mut f: impl FnMut(&mut T)) {
    if !p.is_null() {
        for i in 0..n.max(0) as usize {
            f(unsafe { &mut *p.add(i) });
        }
    }
}

#[cfg(feature = "fmi")]
/// C's `freeModelDataVars`: the names, comments and file names of the variables,
/// which `omc_fmu_init.c` allocates when it reads `_init.bin`.
pub(crate) fn free_var_infos(md: &mut MODEL_DATA) {
    let info = |i: &mut VAR_INFO| unsafe { freeVarInfo(i) };
    each(md.realVarsData, md.nVariablesRealArray, |v| info(&mut v.info));
    each(md.integerVarsData, md.nVariablesIntegerArray, |v| info(&mut v.info));
    each(md.booleanVarsData, md.nVariablesBooleanArray, |v| info(&mut v.info));
    each(md.stringVarsData, md.nVariablesStringArray, |v| info(&mut v.info));
    each(md.realParameterData, md.nParametersRealArray, |v| info(&mut v.info));
    each(md.integerParameterData, md.nParametersIntegerArray, |v| {
        info(&mut v.info)
    });
    each(md.booleanParameterData, md.nParametersBooleanArray, |v| {
        info(&mut v.info)
    });
    each(md.stringParameterData, md.nParametersStringArray, |v| info(&mut v.info));
    each(md.realSensitivityData, md.nSensitivityVars, |v| info(&mut v.info));
    each(md.realAlias, md.nAliasRealArray, |a| info(&mut a.info));
    each(md.integerAlias, md.nAliasIntegerArray, |a| info(&mut a.info));
    each(md.booleanAlias, md.nAliasBooleanArray, |a| info(&mut a.info));
    each(md.stringAlias, md.nAliasStringArray, |a| info(&mut a.info));
}

#[cfg(feature = "fmi")]
/// C's `freeModelDataVarArrays` up to the blocks themselves: the refcounted
/// attribute arrays and unit strings that hang off them.
fn release_var_attributes(md: &mut MODEL_DATA) {
    let real = |v: &mut STATIC_REAL_DATA| unsafe {
        let a = &mut v.attribute;
        omc_array_release(&mut a.start);
        omc_array_release(&mut a.min);
        omc_array_release(&mut a.max);
        omc_array_release(&mut a.positiveNominal);
        omc_array_release(&mut a.nominalSign);
        release_string(&mut a.unit);
        release_string(&mut a.displayUnit);
    };
    each(md.realVarsData, md.nVariablesRealArray, real);
    each(md.realParameterData, md.nParametersRealArray, real);
    each(md.realSensitivityData, md.nSensitivityVars, real);
    let integer = |v: &mut STATIC_INTEGER_DATA| unsafe {
        omc_array_release(&mut v.attribute.start);
        omc_array_release(&mut v.attribute.min);
        omc_array_release(&mut v.attribute.max);
    };
    each(md.integerVarsData, md.nVariablesIntegerArray, integer);
    each(md.integerParameterData, md.nParametersIntegerArray, integer);
    let boolean = |v: &mut STATIC_BOOLEAN_DATA| unsafe { omc_array_release(&mut v.attribute.start) };
    each(md.booleanVarsData, md.nVariablesBooleanArray, boolean);
    each(md.booleanParameterData, md.nParametersBooleanArray, boolean);
    let string = |v: &mut STATIC_STRING_DATA| unsafe { omc_string_array_release(&mut v.attribute.start) };
    each(md.stringVarsData, md.nVariablesStringArray, string);
    each(md.stringParameterData, md.nParametersStringArray, string);
    let alias = |a: &mut DATA_ALIAS| {
        release_string(&mut a.unit);
        release_string(&mut a.displayUnit);
    };
    each(md.realAlias, md.nAliasRealArray, alias);
    each(md.integerAlias, md.nAliasIntegerArray, alias);
    each(md.booleanAlias, md.nAliasBooleanArray, alias);
    each(md.stringAlias, md.nAliasStringArray, alias);
}

/// C's `freeJacobian`, for what `initJacobian` and the model's `initialAnalyticJacobian*`
/// allocated.
pub(crate) fn free_jacobian(j: &mut JACOBIAN) {
    free(&mut j.seedVars);
    free(&mut j.tmpVars);
    free(&mut j.resultVars);
    crate::support::freeSparsePattern(core::mem::replace(&mut j.sparsePattern, core::ptr::null_mut()));
}

#[cfg(feature = "fmi")]
/// What [`initialize_data_struc`] allocated, the Jacobians and `DATA`'s own blocks
/// included.
pub fn free_data_struc(data: *mut DATA, thread_data: *mut threadData_t) {
    let md: &mut MODEL_DATA = unsafe { &mut *(*data).modelData };
    let si: &mut SIMULATION_INFO = unsafe { &mut *(*data).simulationInfo };

    let local = unsafe { (*data).localData };
    if !local.is_null() {
        for i in 0..RING {
            let mut sd = unsafe { *local.add(i) };
            if sd.is_null() {
                continue;
            }
            unsafe {
                free(&mut (*sd).realVars);
                free(&mut (*sd).integerVars);
                free(&mut (*sd).booleanVars);
                free_string_roots(&mut (*sd).stringVars, md.nVariablesString);
            }
            free(&mut sd);
        }
        unsafe { free(&mut (*data).localData) };
    }

    crate::sync::free(data);
    crate::operators::free(data);
    crate::spatial::free(data);
    free(&mut md.samplesInfo);
    free(&mut si.nextSampleTimes);
    free(&mut si.samples);
    free(&mut si.baseClocks);
    for p in [
        &mut si.zeroCrossings,
        &mut si.zeroCrossingsPre,
        &mut si.zeroCrossingsBackup,
        &mut si.states_left,
        &mut si.states_right,
        &mut si.realVarsOld,
        &mut si.realVarsPre,
        &mut si.realParameter,
        &mut si.inputVars,
        &mut si.outputVars,
        &mut si.setcVars,
        &mut si.datainputVars,
        &mut si.setbVars,
    ] {
        free(p);
    }
    free(&mut si.relations);
    free(&mut si.relationsPre);
    free(&mut si.storedRelations);
    free(&mut si.relationsSettled);
    free(&mut si.relationsOutside);
    free(&mut si.mathEventsValuePre);
    free(&mut si.zeroCrossingIndex);
    free(&mut si.integerVarsOld);
    free(&mut si.booleanVarsOld);
    free(&mut si.integerVarsPre);
    free(&mut si.booleanVarsPre);
    free(&mut si.integerParameter);
    free(&mut si.booleanParameter);
    free_string_roots(&mut si.stringVarsOld, md.nVariablesString);
    free_string_roots(&mut si.stringVarsPre, md.nVariablesString);
    free_string_roots(&mut si.stringParameter, md.nParametersString);

    crate::systems::free_linear_systems(data);
    crate::nls::free_nonlinear_systems(data, thread_data);
    crate::mixed::free_mixed_systems(data);
    free(&mut si.mixedSystemData);
    free(&mut si.linearSystemData);
    free(&mut si.nonlinearSystemData);
    free(&mut si.stateSetData);
    free(&mut si.daeModeData);
    if !si.analyticJacobians.is_null() {
        for i in 0..(md.nJacobians as usize).max(1) {
            free_jacobian(unsafe { &mut *si.analyticJacobians.add(i) });
        }
        free(&mut si.analyticJacobians);
    }
    free(&mut si.extObjs);
    free(&mut si.workerSolveFlags);
    free(&mut si.chatteringInfo.lastTimes);

    for p in [
        &mut si.realVarsIndex,
        &mut si.integerVarsIndex,
        &mut si.booleanVarsIndex,
        &mut si.stringVarsIndex,
        &mut si.realParamsIndex,
        &mut si.integerParamsIndex,
        &mut si.booleanParamsIndex,
        &mut si.stringParamsIndex,
        &mut si.realAliasIndex,
        &mut si.integerAliasIndex,
        &mut si.booleanAliasIndex,
        &mut si.stringAliasIndex,
    ] {
        free(p);
    }
    for p in [
        &mut si.realAliasReverseIndex,
        &mut si.integerAliasReverseIndex,
        &mut si.booleanAliasReverseIndex,
        &mut si.stringAliasReverseIndex,
    ] {
        free(p);
    }
    // `read_experiment`'s, `omc_fmu_init_experiment`'s and `setupDataStruc`'s
    // `GC_strdup`s.
    for p in [
        &mut si.solverMethod,
        &mut si.outputFormat,
        &mut si.variableFilter,
        &mut si.OPENMODELICAHOME,
    ] {
        unsafe { omc_rc_release(core::mem::replace(p, core::ptr::null()) as *mut c_void) };
    }
    for p in [
        &mut si.realVarsReverseIndex,
        &mut si.integerVarsReverseIndex,
        &mut si.booleanVarsReverseIndex,
        &mut si.stringVarsReverseIndex,
        &mut si.realParamsReverseIndex,
        &mut si.integerParamsReverseIndex,
        &mut si.booleanParamsReverseIndex,
        &mut si.stringParamsReverseIndex,
    ] {
        free(p);
    }

    release_var_attributes(md);
    free(&mut md.realVarsData);
    free(&mut md.integerVarsData);
    free(&mut md.booleanVarsData);
    free(&mut md.stringVarsData);
    free(&mut md.realParameterData);
    free(&mut md.integerParameterData);
    free(&mut md.booleanParameterData);
    free(&mut md.stringParameterData);
    free(&mut md.realSensitivityData);
    free(&mut md.realAlias);
    free(&mut md.integerAlias);
    free(&mut md.booleanAlias);
    free(&mut md.stringAlias);
    free(&mut md.resourcesDir);

    unsafe {
        free(&mut (*data).simulationInfo);
        free(&mut (*data).modelData);
    }
    let mut d = data;
    free(&mut d);
    unsafe { omc_assert_warnings_free(thread_data) };
    let mut td = thread_data;
    free(&mut td);
}

/// The systems' own allocation, once `analyticJacobians` exists for a torn
/// system's Jacobian to be initialized into. C's `initializeLinearSystems` and
/// friends, which an FMU calls one by one.
pub fn initialize_systems(data: *mut DATA, thread_data: *mut threadData_t) {
    let steps: [fn(*mut DATA, *mut threadData_t); 4] = [
        crate::systems::initialize_linear_systems,
        crate::nls::initialize_nonlinear_systems,
        crate::stateset::initialize_state_sets,
        crate::mixed::initialize_mixed_systems,
    ];
    for step in steps {
        step(data, thread_data);
        if crate::support::raised(thread_data) {
            return;
        }
    }
}

/// The flat address space the shared driver addresses the model through, and what
/// has to exist before it can be laid out. No C counterpart: a C runtime reads
/// `DATA` directly.
pub fn build_rt(data: *mut DATA, thread_data: *mut threadData_t) -> RtData {
    let md: &mut MODEL_DATA = unsafe { &mut *(*data).modelData };
    let si: &mut SIMULATION_INFO = unsafe { &mut *(*data).simulationInfo };
    let cb = unsafe { &*(*data).callback };
    // The sizes of a resizable Jacobian are the values of structural parameters
    // (possibly changed with -override); the initialization sets the same values
    // again later.
    crate::fmi::setAllParamsToStart(si, md);
    init_jac_a(data, thread_data);
    crate::linearize::initialize(data, thread_data);
    crate::datarecon::initialize(data, thread_data);
    // Before the layout: only the model knows how many sub-clocks a base clock has,
    // and the flat sub-clock region is sized from the total.
    crate::sync::init_clocks(data, thread_data);
    crate::sync::mark_fresh(data);
    crate::optimization::initialize(data, thread_data);
    let fmi_der = crate::fmi_der::initialize(data, thread_data);

    let layout = layout_for(data, md, si, cb);
    let prof_off = extra(&layout, md).end.next_multiple_of(8);
    #[cfg(feature = "fmi")]
    let run_state = {
        let mut state = Box::new(crate::support::RunState::new(data));
        crate::support::RUN_STATE.set(&mut *state);
        state
    };
    let mut rt = RtData {
        data,
        thread_data,
        layout,
        owned: vec![0u8; (prof_off + prof_clocks(md) * 40) as usize],
        prof_off,
        regions: Vec::new(),
        slots: Vec::new(),
        plain: Vec::new(),
        map: None,
        fmi_der,
        #[cfg(feature = "fmi")]
        _run_state: run_state,
    };
    build_regions(&mut rt);
    rt
}

/// `analyticJacobians[INDEX_JAC_A]`, the ODE Jacobian the solvers ask for, once the
/// model's `initialAnalyticJacobianA` has filled it. Null where the model has none.
pub fn jac_a_ptr(data: *mut DATA) -> *mut JACOBIAN {
    jac_ptr(data, unsafe { (*(*data).callback).INDEX_JAC_A })
}

/// [`jac_a_ptr`] for the readers.
pub fn jac_a(data: *mut DATA) -> Option<&'static JACOBIAN> {
    unsafe { jac_a_ptr(data).as_ref() }
}

/// `analyticJacobians[INDEX_JAC_ADJ]` once [`init_jac_a`] initialized it.
pub fn jac_adj_ptr(data: *mut DATA) -> *mut JACOBIAN {
    let a = jac_ptr(data, unsafe { (*(*data).callback).INDEX_JAC_ADJ });
    match unsafe { a.as_ref() } {
        Some(j) if !j.seedVarsAdj.is_null() && !j.resultVarsAdj.is_null() && j.evalRow.is_some() => a,
        _ => core::ptr::null_mut(),
    }
}

fn jac_ptr(data: *mut DATA, index: c_int) -> *mut JACOBIAN {
    let si = unsafe { &*(*data).simulationInfo };
    if index < 0 || si.analyticJacobians.is_null() {
        return core::ptr::null_mut();
    }
    unsafe { si.analyticJacobians.add(index as usize) }
}

static JAC_ADJ_WORDS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// C's solvers each run `initialAnalyticJacobianA` at setup; the layout needs the
/// shape before the driver starts, so it runs once here instead.
fn init_jac_a(data: *mut DATA, thread_data: *mut threadData_t) {
    let j = jac_a_ptr(data);
    if j.is_null() {
        return;
    }
    let ok = match unsafe { (*(*data).callback).initialAnalyticJacobianA } {
        Some(f) => (unsafe { f(data, thread_data, j) }) == 0,
        None => false,
    };
    let cb = unsafe { &*(*data).callback };
    let needs_adjoint = openmodelica_sim_meta::simflags::with_flags(|f| {
        use openmodelica_sim_meta::simflags::JacobianMethod;
        matches!(
            f.jacobian,
            Some(JacobianMethod::ColoredSymJacAdj | JacobianMethod::BicoloredSymJac)
        )
    });
    let adj = jac_ptr(data, cb.INDEX_JAC_ADJ);
    if needs_adjoint && !adj.is_null() {
        let ok = match cb.initialAnalyticJacobianADJ {
            Some(f) => (unsafe { f(data, thread_data, adj) }) == 0,
            None => false,
        };
        if ok {
            let a = unsafe { &*adj };
            // Coloring columns of J^T colors rows of J.
            crate::support::computeColumnColoring(a.sparsePatternT, a.sizeCols as c_uint, a.sizeRows as c_uint);
        } else {
            unsafe { (*adj).evalRow = None };
        }
    }
    let words = match unsafe { jac_adj_ptr(data).as_ref() } {
        Some(a) => (a.sizeCols + a.sizeRows + a.sizeTmpVarsAdj) as u32,
        None => 0,
    };
    JAC_ADJ_WORDS.store(words, core::sync::atomic::Ordering::Relaxed);
}

/// The flat words the Jacobian window holds: its seeds then its results.
fn jac_a_words(data: *mut DATA) -> u32 {
    match jac_a(data) {
        Some(j) if !j.seedVars.is_null() && !j.resultVars.is_null() => (j.sizeCols + j.sizeRows) as u32,
        _ => 0,
    }
}

/// The layout the driver addresses this model through. Regions C stores itself
/// are mapped onto it; the rest is the driver's own and lives in `RtData::owned`.
fn layout_for(
    data: *mut DATA,
    md: &MODEL_DATA,
    _si: &SIMULATION_INFO,
    cb: &OpenModelicaGeneratedFunctionCallbacks,
) -> Layout {
    // C's `homotopySupport`: whether any nonlinear system carries the operator.
    // `callback->homotopyMethod` only says *which* continuation would run.
    let has_homotopy =
        (0..md.nNonLinearSystems as usize).any(|i| unsafe { (*_si.nonlinearSystemData.add(i)).homotopySupport != 0 });
    let n_states = md.nStates as u32;
    let n_real_alg = (md.nVariablesReal - 2 * md.nStates).max(0) as u32;
    let dae = { md.nStateSets >= 0 && !_si.daeModeData.is_null() }.then(|| unsafe { &*_si.daeModeData });
    let compiled_dae_mode =
        dae.is_some_and(|d| d.evaluateDAEResiduals.is_some()) && unsafe { crate::support::compiledInDAEMode } != 0;
    let (n_dae_res, n_dae_aux, n_dae_alg) = match dae {
        Some(d) if compiled_dae_mode => (
            d.nResidualVars as u32,
            d.nAuxiliaryVars as u32,
            d.nAlgebraicDAEVars as u32,
        ),
        _ => (0, 0, 0),
    };
    let mut layout = Layout::new(
        n_states,
        n_real_alg,
        md.nParametersReal as u32,
        md.nVariablesInteger as u32,
        md.nParametersInteger as u32,
        md.nVariablesBoolean as u32,
        md.nParametersBoolean as u32,
        md.nVariablesString as u32,
        md.nParametersString as u32,
        md.nExtObjs as u32,
        md.nSamples as u32,
        md.nZeroCrossings as u32,
        md.nRelations as u32,
        // Each `$STATESET`'s Jacobian seeds and result rows, which the driver
        // addresses as memory. They are C's `JACOBIAN`'s own arrays; the region map
        // below points at them rather than copying.
        crate::stateset::scratch_words(data),
        jac_a_words(data),
        md.nMathEvents as u32,
        (md.nSensitivityVars - md.nSensitivityParamVars).max(0) as u32,
        n_dae_res,
        n_dae_aux,
        n_dae_alg,
        md.nBaseClocks as u32,
        crate::sync::n_sub_clocks(data),
        crate::linearize::words(md),
        crate::optimization::n_attrs(md),
        0, // bound-attribute log
        // Always generated (a stub when there are none) and reporting the offending
        // equation itself, so this is a flag rather than a count.
        cb.functionRemovedInitialEquations.is_some() as u32,
        // `has_when` marks the wasm-jit form of `functionAlgebraics` (the discrete
        // update); C's is the plain algebraic pass, the engine adds `storePreValues`.
        false,
        has_homotopy,
        openmodelica_sim_meta::HomotopyMethod::from_code(cb.homotopyMethod as u8),
        cb.functionInitialEquations_lambda0.is_some(),
        md.nDelayExpressions > 0 || md.nSpatialDistributions > 0,
        true,
        compiled_dae_mode,
    );
    layout.has_spatial_distribution = md.nSpatialDistributions > 0;
    layout
}

/// A region whose backing is not [`Backing::Direct`]; separate from the `direct`
/// closure below because that one borrows the list for its whole life.
fn direct_region(regions: &mut Vec<Region>, start: u32, bytes: u32, backing: Backing) {
    if bytes > 0 {
        regions.push(Region {
            start,
            end: start + bytes,
            backing,
        });
    }
}

pub fn build_regions(rt: &mut RtData) {
    let l = rt.layout;
    let md = rt.model();
    let si = rt.info();
    let sd0 = rt.local(0);
    let sd1 = rt.local(1);
    let n_real = md.nVariablesReal as u32;
    let n_int = md.nVariablesInteger as u32;
    let n_bool = md.nVariablesBoolean as u32;

    let mut regions: Vec<Region> = Vec::new();
    let mut direct = |start: u32, bytes: u32, base: *mut c_void| {
        if bytes > 0 {
            regions.push(Region {
                start,
                end: start + bytes,
                backing: Backing::Direct(base as *mut u8),
            });
        }
    };

    // `time` is a field of SIMULATION_DATA, not part of `realVars`.
    direct(0, 8, &mut sd0.timeValue as *mut f64 as *mut c_void);
    direct(REAL_OFF, n_real * 8, sd0.realVars as *mut c_void);
    direct(
        l.rparam_off,
        md.nParametersReal as u32 * 8,
        si.realParameter as *mut c_void,
    );
    direct(l.bool_off, n_bool * 4, sd0.booleanVars as *mut c_void);
    direct(
        l.bparam_off,
        md.nParametersBoolean as u32 * 4,
        si.booleanParameter as *mut c_void,
    );
    direct(l.pre_real_off, n_real * 8, si.realVarsPre as *mut c_void);
    direct(l.pre_bool_off, n_bool * 4, si.booleanVarsPre as *mut c_void);
    direct(l.old_real_off, n_real * 8, sd1.realVars as *mut c_void);
    direct(l.terminate_off, 4, crate::support::terminate_slot() as *mut c_void);
    direct(l.terminal_off, 4, &mut si.terminal as *mut c_int as *mut c_void);
    direct(l.initial_off, 4, &mut si.initial as *mut c_int as *mut c_void);
    direct(l.lambda_off, 8, &mut si.lambda as *mut f64 as *mut c_void);
    // Only a symbolic DAE mode Jacobian reads `cj`, and that needs `jac_a`.
    if let Some(j) = unsafe { jac_a_ptr(rt.data).as_mut() } {
        direct(l.dae_cj_off, 8, &mut j.dae_cj as *mut f64 as *mut c_void);
    }
    direct(
        l.skip_start_off,
        4,
        &mut si.skipStartEquations as *mut c_int as *mut c_void,
    );
    direct(l.sample_active_off, l.n_samples * 4, si.samples as *mut c_void);
    direct(l.zc_off, l.n_zc * 8, si.zeroCrossings as *mut c_void);
    direct(l.zc_pre_off, l.n_zc * 8, si.zeroCrossingsPre as *mut c_void);
    direct(l.zc_probe_off, l.n_zc * 8, si.zeroCrossingsBackup as *mut c_void);
    direct(l.relations_off, l.n_rel * 4, si.relations as *mut c_void);
    direct(l.stored_rel_off, l.n_rel * 4, si.storedRelations as *mut c_void);
    direct(l.relations_pre_off, l.n_rel * 4, si.relationsPre as *mut c_void);
    direct(l.rel_settled_off, l.n_rel * 4, si.relationsSettled as *mut c_void);
    direct(l.rel_outside_off, l.n_rel * 4, si.relationsOutside as *mut c_void);
    direct(
        l.mark_rel_outside_off,
        4,
        &mut si.markRelationsOutside as *mut c_int as *mut c_void,
    );
    direct(l.mathevents_off, l.n_math * 8, si.mathEventsValuePre as *mut c_void);
    direct(l.zctol_off, 8, crate::support::zc_tol_slot() as *mut c_void);
    direct(l.nls_fail_off, 4, crate::support::nls_fail_slot() as *mut c_void);
    // Past the layout: C's `currentContext`, which the driver's `setContext`
    // writes and both `solve_linear_system` (`reuseMatrixJac`) and the nonlinear
    // solver's `updateInitialGuessDB` read.
    direct(
        l.total + CONTEXT_OFF,
        4,
        &mut si.currentContext as *mut c_int as *mut c_void,
    );
    let x = extra(&l, md);
    for (off, bytes, base) in crate::fmi_der::regions(&rt.fmi_der, x.fmi_der) {
        direct(off, bytes, base);
    }
    direct(
        x.input_vars,
        md.nInputVars.max(0) as u32 * 8,
        si.inputVars as *mut c_void,
    );
    direct(
        x.output_vars,
        md.nOutputVars.max(0) as u32 * 8,
        si.outputVars as *mut c_void,
    );
    direct(
        x.recon_in,
        md.ndataReconVars.max(0) as u32 * 8,
        si.datainputVars as *mut c_void,
    );
    direct(x.recon_setc, md.nSetcVars.max(0) as u32 * 8, si.setcVars as *mut c_void);
    direct(x.recon_setb, md.nSetbVars.max(0) as u32 * 8, si.setbVars as *mut c_void);
    for (off, bytes, base) in crate::stateset::regions(rt.data, &l) {
        direct(off, bytes, base);
    }
    direct(
        l.clock_fire_off,
        l.n_base_clocks * 4,
        crate::sync::fire_flags(rt.data) as *mut c_void,
    );
    if let Some(j) = jac_a(rt.data)
        && !j.seedVars.is_null()
        && !j.resultVars.is_null()
    {
        direct(l.nls_jac_off, (j.sizeCols * 8) as u32, j.seedVars.cast());
        direct(
            l.nls_jac_off + (j.sizeCols * 8) as u32,
            (j.sizeRows * 8) as u32,
            j.resultVars.cast(),
        );
    }
    if let Some(a) = unsafe { jac_adj_ptr(rt.data).as_ref() } {
        let (cols, rows) = ((a.sizeCols * 8) as u32, (a.sizeRows * 8) as u32);
        direct(x.jac_adj, rows, a.seedVarsAdj.cast());
        direct(x.jac_adj + rows, cols, a.resultVarsAdj.cast());
        if !a.tmpVarsAdj.is_null() {
            direct(
                x.jac_adj + cols + rows,
                (a.sizeTmpVarsAdj * 8) as u32,
                a.tmpVarsAdj.cast(),
            );
        }
    }
    if l.n_dae_res > 0 {
        direct(
            l.dae_res_off,
            l.n_dae_res * 8,
            unsafe { (*si.daeModeData).residualVars } as *mut c_void,
        );
        direct(
            l.dae_aux_off,
            l.n_dae_aux * 8,
            unsafe { (*si.daeModeData).auxiliaryVars } as *mut c_void,
        );
    }

    for (off, bytes, base) in crate::optimization::regions(rt.data, &l) {
        direct_region(&mut regions, off, bytes, Backing::Direct(base as *mut u8));
    }
    for (off, bytes, bc, sc) in crate::sync::regions(rt.data, &l) {
        let backing = match bc.is_null() {
            true => Backing::SubClocks(sc),
            false => Backing::BaseClocks(bc),
        };
        direct_region(&mut regions, off, bytes, backing);
    }
    if n_int > 0 {
        regions.push(Region {
            start: l.int_off,
            end: l.int_off + n_int * 4,
            backing: Backing::Direct(sd0.integerVars as *mut u8),
        });
        regions.push(Region {
            start: l.pre_int_off,
            end: l.pre_int_off + n_int * 4,
            backing: Backing::Direct(si.integerVarsPre as *mut u8),
        });
    }
    if md.nParametersInteger > 0 {
        regions.push(Region {
            start: l.iparam_off,
            end: l.iparam_off + md.nParametersInteger as u32 * 4,
            backing: Backing::Direct(si.integerParameter as *mut u8),
        });
    }
    if l.n_samples > 0 {
        regions.push(Region {
            start: l.sample_off,
            end: l.sample_off + l.n_samples * 16,
            backing: Backing::Samples(md.samplesInfo),
        });
    }
    // The real `start` attributes: C's `input_function_updateStartValues` and the
    // driver's `-csvInput`/`-iif` imports both write them, so there is one copy.
    if n_real > 0 {
        regions.push(Region {
            start: l.start_off,
            end: l.start_off + n_real * 8,
            backing: Backing::RealStart(md.realVarsData, si.realVarsReverseIndex),
        });
    }
    // String and external-object handles: a `modelica_string` is a pointer here
    // and a 4-byte handle in the flat layout, and the driver only ever moves them
    // around, so neither side reads the other's.
    for (start, count) in [
        (l.str_off, md.nVariablesString as u32),
        (l.sparam_off, md.nParametersString as u32),
        (l.eobj_off, md.nExtObjs as u32),
    ] {
        if count > 0 {
            regions.push(Region {
                start,
                end: start + count * 4,
                backing: Backing::Opaque,
            });
        }
    }

    regions.sort_by_key(|r| r.start);
    rt.regions = regions;
    index_slots(rt);
}

/// [`RtData::slots`] and [`RtData::plain`] for the current regions. Left empty,
/// which sends every access the long way, if a region is not slot-aligned or the
/// runs do not fit a `u16`.
fn index_slots(rt: &mut RtData) {
    rt.slots.clear();
    rt.plain.clear();
    rt.map = None;
    let n = rt.owned.len() / 4;
    let owned = rt.owned.as_mut_ptr() as usize;
    let mut slots = vec![0u16; n];
    let mut plain: Vec<usize> = Vec::new();
    let mut at = 0usize;
    for r in &rt.regions {
        let (s, e) = (r.start as usize / 4, r.end as usize / 4);
        if r.start % 4 != 0 || r.end % 4 != 0 || s < at {
            return;
        }
        // Past the buffer: the slots stop before it.
        if e > n {
            slots.truncate(s);
            break;
        }
        if s > at {
            slots[at..s].fill(plain.len() as u16);
            plain.push(owned);
        }
        slots[s..e].fill(plain.len() as u16);
        plain.push(match r.backing {
            Backing::Direct(base) => (base as usize).wrapping_sub(r.start as usize),
            _ => 0,
        });
        at = e;
    }
    if at < slots.len() {
        slots[at..].fill(plain.len() as u16);
        plain.push(owned);
    }
    if plain.len() <= u16::MAX as usize && !slots.is_empty() {
        rt.slots = slots;
        rt.plain = plain;
        rt.map = Some(openmodelica_sim_meta::driver::DirectMap {
            slots: rt.slots.as_ptr(),
            n_slots: rt.slots.len(),
            plain: rt.plain.as_ptr(),
        });
    }
}

/// `allocateArrayIndexMaps` + `computeVarIndices` + the reverse maps.
fn array_index_maps(md: &mut MODEL_DATA, si: &mut SIMULATION_INFO) {
    let sr = core::mem::size_of::<STATIC_REAL_DATA>();
    let sint = core::mem::size_of::<STATIC_INTEGER_DATA>();
    let sb = core::mem::size_of::<STATIC_BOOLEAN_DATA>();
    let ss = core::mem::size_of::<STATIC_STRING_DATA>();

    calculate_all_scalar_length(md);

    let index = |data: *const u8, stride: usize, n: c_long| -> *mut usize {
        let out: *mut usize = calloc(n as usize + 1);
        let mut acc = 0usize;
        unsafe {
            *out = 0;
            for i in 0..n as usize {
                let dim = &*(data.add(i * stride) as *const DIMENSION_INFO);
                acc += dim.scalar_length;
                *out.add(i + 1) = acc;
            }
        }
        out
    };
    let identity = |n: c_long| -> *mut usize {
        let out: *mut usize = calloc(n as usize + 1);
        for i in 0..=n as usize {
            unsafe { *out.add(i) = i };
        }
        out
    };

    si.realVarsIndex = index(md.realVarsData.cast(), sr, md.nVariablesRealArray);
    si.integerVarsIndex = index(md.integerVarsData.cast(), sint, md.nVariablesIntegerArray);
    si.booleanVarsIndex = index(md.booleanVarsData.cast(), sb, md.nVariablesBooleanArray);
    si.stringVarsIndex = index(md.stringVarsData.cast(), ss, md.nVariablesStringArray);
    si.realParamsIndex = index(md.realParameterData.cast(), sr, md.nParametersRealArray);
    si.integerParamsIndex = index(md.integerParameterData.cast(), sint, md.nParametersIntegerArray);
    si.booleanParamsIndex = index(md.booleanParameterData.cast(), sb, md.nParametersBooleanArray);
    si.stringParamsIndex = index(md.stringParameterData.cast(), ss, md.nParametersStringArray);
    si.realAliasIndex = identity(md.nAliasRealArray);
    si.integerAliasIndex = identity(md.nAliasIntegerArray);
    si.booleanAliasIndex = identity(md.nAliasBooleanArray);
    si.stringAliasIndex = identity(md.nAliasStringArray);

    let reverse = |vars_index: *const usize, n_array: c_long| -> *mut array_index_t {
        let total = if n_array > 0 {
            unsafe { *vars_index.add(n_array as usize) }
        } else {
            0
        };
        let out: *mut array_index_t = calloc(total.max(1));
        for a in 0..n_array as usize {
            let (from, to) = unsafe { (*vars_index.add(a), *vars_index.add(a + 1)) };
            for (k, s) in (from..to).enumerate() {
                unsafe {
                    *out.add(s) = array_index_t {
                        array_idx: a,
                        dim_idx: k,
                        ..core::mem::zeroed()
                    }
                };
            }
        }
        out
    };
    si.realVarsReverseIndex = reverse(si.realVarsIndex, md.nVariablesRealArray);
    si.integerVarsReverseIndex = reverse(si.integerVarsIndex, md.nVariablesIntegerArray);
    si.booleanVarsReverseIndex = reverse(si.booleanVarsIndex, md.nVariablesBooleanArray);
    si.stringVarsReverseIndex = reverse(si.stringVarsIndex, md.nVariablesStringArray);
    si.realParamsReverseIndex = reverse(si.realParamsIndex, md.nParametersRealArray);
    si.integerParamsReverseIndex = reverse(si.integerParamsIndex, md.nParametersIntegerArray);
    si.booleanParamsReverseIndex = reverse(si.booleanParamsIndex, md.nParametersBooleanArray);
    si.stringParamsReverseIndex = reverse(si.stringParamsIndex, md.nParametersStringArray);
    si.realAliasReverseIndex = reverse(si.realAliasIndex, md.nAliasRealArray);
    si.integerAliasReverseIndex = reverse(si.integerAliasIndex, md.nAliasIntegerArray);
    si.booleanAliasReverseIndex = reverse(si.booleanAliasIndex, md.nAliasBooleanArray);
    si.stringAliasReverseIndex = reverse(si.stringAliasIndex, md.nAliasStringArray);
}

/// C's `calculateAllScalarLength`: the integer parameters' start values are the
/// structural parameters a dimension may be given by, and they are known here.
pub fn calculate_all_scalar_length(md: &mut MODEL_DATA) {
    let sr = core::mem::size_of::<STATIC_REAL_DATA>();
    let sint = core::mem::size_of::<STATIC_INTEGER_DATA>();
    let sb = core::mem::size_of::<STATIC_BOOLEAN_DATA>();
    let ss = core::mem::size_of::<STATIC_STRING_DATA>();
    for (data, stride, count) in [
        (md.realVarsData.cast::<u8>(), sr, md.nVariablesRealArray),
        (md.integerVarsData.cast::<u8>(), sint, md.nVariablesIntegerArray),
        (md.booleanVarsData.cast::<u8>(), sb, md.nVariablesBooleanArray),
        (md.stringVarsData.cast::<u8>(), ss, md.nVariablesStringArray),
        (md.realParameterData.cast::<u8>(), sr, md.nParametersRealArray),
        (md.integerParameterData.cast::<u8>(), sint, md.nParametersIntegerArray),
        (md.booleanParameterData.cast::<u8>(), sb, md.nParametersBooleanArray),
        (md.stringParameterData.cast::<u8>(), ss, md.nParametersStringArray),
    ] {
        for i in 0..count as usize {
            let dim = unsafe { &mut *(data.add(i * stride) as *mut DIMENSION_INFO) };
            dim.scalar_length = calculate_length(dim, md);
        }
    }
}

/// C's `calculateLength`: the product of the declared dimensions, a dimension
/// given by value reference resolved against the integer parameters.
fn calculate_length(dim: &mut DIMENSION_INFO, md: &MODEL_DATA) -> usize {
    if dim.numberOfDimensions == 0 || dim.dimensions.is_null() {
        return 1;
    }
    let mut length = 1usize;
    for k in 0..dim.numberOfDimensions {
        let d = unsafe { &mut *dim.dimensions.add(k) };
        if d.ty == 1 {
            let mut found = None;
            for i in 0..md.nParametersIntegerArray as usize {
                let p = unsafe { &*md.integerParameterData.add(i) };
                if p.info.id as modelica_integer == d.valueReference {
                    found = Some(p.attribute.start.elem_at(0, 0));
                    break;
                }
            }
            d.start = found.unwrap_or(0);
        }
        length = length.saturating_mul(d.start.max(0) as usize);
    }
    length
}
