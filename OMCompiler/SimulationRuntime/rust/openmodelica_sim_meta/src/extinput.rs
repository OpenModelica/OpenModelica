//! `-csvInput`: the external input trajectory, C's `simulation/solver/external_input.c`.
//!
//! Applied once at initialization, where C lets the file set the inputs' start
//! values (`initializeModel`), then armed for the integration loop and for the
//! optimizer's initial guess — but not for the Ipopt iterations, whose inputs
//! come from `vopt`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::driver::Result;
use crate::omclog;

/// C's `EXTERNAL_INPUT_KIND`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// No column in the file: the input keeps its start value.
    None,
    /// Interpolated between the rows.
    Real,
    /// Integer, Boolean or enumeration: changed by events.
    Discrete,
}

/// C's `simulationInfo->external_input`.
pub(crate) struct ExternalInput {
    /// Sample times, ascending.
    t: Vec<f64>,
    /// `u[step][input]`, 0 for an input the file has no column for.
    u: Vec<Vec<f64>>,
    /// The bracket `[i, i+1]` the last update used; the search continues from it.
    i: usize,
    kind: Vec<Kind>,
    /// The times at which a discrete input changes.
    event_times: Vec<f64>,
}

impl ExternalInput {
    /// C's `externalInputallocate`: read the csv and map its columns onto the input
    /// variables by name. `None` for a file without rows (C's `active = 0`).
    fn load(file: &str, input_names: &[&str], discrete: &[bool]) -> Result<Option<Self>> {
        // `-inputPath` is already folded in by `simflags::parse`.
        let path = String::from(file);
        let Some(text) = read_file(&path) else {
            eprintln!("Failed to read CSV-file {path}");
            return Err(LOAD_FAILED);
        };
        // C's `read_csv`: a leading `"sep=<c>"` names the delimiter and the data
        // starts at byte 8; without it the delimiter is a comma.
        let b = text.as_bytes();
        let (sep, body) = match b {
            [b'"', b's', b'e', b'p', b'=', c, ..] if b.len() > 8 => (*c as char, &text[8..]),
            _ => (',', &text[..]),
        };
        let mut lines = body.lines().filter(|l| !l.trim().is_empty());
        let Some(header) = lines.next() else {
            return Ok(None);
        };
        let header: Vec<String> = header.split(sep).map(unquote).collect();
        // Which csv column feeds each input; -1 in C, `None` here.
        let col: Vec<Option<usize>> = input_names.iter().map(|n| header.iter().position(|h| h == n)).collect();
        let kind: Vec<Kind> = col
            .iter()
            .zip(discrete)
            .map(|(col, discrete)| match (col, discrete) {
                (None, _) => Kind::None,
                (_, false) => Kind::Real,
                (_, true) => Kind::Discrete,
            })
            .collect();
        let number = |cell: &str| {
            let cell = unquote(cell);
            if cell.is_empty() {
                return Ok(0.0);
            }
            cell.parse::<f64>().map_err(|_| {
                eprintln!("Found non-double data in csv result-file: {cell}");
                eprintln!("Failed to read CSV-file {path}");
                LOAD_FAILED
            })
        };
        let mut t = Vec::new();
        let mut u: Vec<Vec<f64>> = Vec::new();
        for line in lines {
            let row: Vec<f64> = line.split(sep).map(number).collect::<Result<_>>()?;
            let Some(&time) = row.first() else { continue };
            t.push(time);
            u.push(
                col.iter()
                    .map(|c| c.and_then(|c| row.get(c).copied()).unwrap_or(0.0))
                    .collect(),
            );
        }
        if t.is_empty() {
            return Ok(None);
        }
        if omclog::active(omclog::SIMULATION) {
            let mut out = String::from("\nExternal Input");
            out.push_str("\n========================================================");
            for (k, time) in t.iter().enumerate() {
                out.push_str(&format!("\nInput: t={time:.6}   \t"));
                for (j, v) in u[k].iter().enumerate() {
                    out.push_str(&format!("u{}(t)= {v:.6} \t", j + 1));
                }
            }
            out.push_str("\n========================================================\n");
            crate::driver::log_line(omclog::SIMULATION, omclog::INFO, &out);
        }
        let changes = |k: usize| (0..kind.len()).any(|j| kind[j] == Kind::Discrete && u[k][j] != u[k - 1][j]);
        let event_times = (1..t.len()).filter(|&k| changes(k)).map(|k| t[k]).collect();
        Ok(Some(ExternalInput {
            t,
            u,
            i: 0,
            kind,
            event_times,
        }))
    }

    /// C's `externalInputEvent`: all inputs at their right limit at `time`.
    fn event(&mut self, time: f64, inputs: &mut [f64]) {
        let row = self.t.partition_point(|&t| t <= time).saturating_sub(1);
        self.set(Kind::Discrete, row, inputs);
        self.i = row.min(self.t.len().saturating_sub(2));
        self.update(time, inputs);
    }

    /// The next time after `time` at which a discrete input changes.
    fn next_event(&self, time: f64) -> f64 {
        let k = self.event_times.partition_point(|&t| t <= time);
        self.event_times.get(k).copied().unwrap_or(f64::INFINITY)
    }

    /// C's `externalInputUpdate`: the Real inputs at `time`, linearly interpolated in
    /// the bracket the sample times give.
    pub(crate) fn update(&mut self, time: f64, inputs: &mut [f64]) {
        let n = self.t.len();
        if n < 2 {
            self.set(Kind::Real, 0, inputs);
            return;
        }
        while self.i > 0 && time < self.t[self.i] {
            self.i -= 1;
        }
        while time > self.t[self.i + 1] && self.i + 1 < n - 1 {
            self.i += 1;
        }
        let (t1, t2) = (self.t[self.i], self.t[self.i + 1]);
        if time == t2 || t1 == t2 {
            self.set(Kind::Real, self.i + 1, inputs);
            return;
        }
        if time == t1 {
            self.set(Kind::Real, self.i, inputs);
            return;
        }
        let dt = t2 - t1;
        for (k, out) in inputs.iter_mut().enumerate() {
            if self.kind[k] != Kind::Real {
                continue;
            }
            let (u1, u2) = (self.u[self.i][k], self.u[self.i + 1][k]);
            *out = if u1 == u2 {
                u1
            } else {
                (u1 * (dt + t1 - time) + (time - t1) * u2) / dt
            };
        }
    }

    fn set(&self, kind: Kind, row: usize, inputs: &mut [f64]) {
        for ((input, &v), &k) in inputs.iter_mut().zip(&self.u[row]).zip(&self.kind) {
            if k == kind {
                *input = v;
            }
        }
    }
}

const LOAD_FAILED: &str = "-csvInput: the file could not be read";

/// One field as libcsv hands it to C's `read_csv`: unquoted, `""` collapsed.
fn unquote(field: &str) -> String {
    let f = field.trim();
    match f.strip_prefix('"').and_then(|f| f.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => String::from(f),
    }
}

/// A whole file as text. Host-only: the in-wasm runtime has no `std::fs`, and
/// [`crate::simflags::check`] rejects the flag there.
pub(crate) fn read_file(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Which slot of an input the file's value goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Start,
    Live,
}

/// C's `externalInputUpdate` + `input_function` as one step.
pub(crate) struct ExtInputHook {
    pub(crate) ext: ExternalInput,
    /// `SimData` offset and width of each input variable, in input order.
    slots: Vec<(u32, crate::WTy)>,
    /// Scratch mirroring C's `simulationInfo->inputVars`.
    inputs: Vec<f64>,
}

impl ExtInputHook {
    /// `None` when the flag is absent, the file has no rows or the model has no
    /// input.
    pub(crate) fn load(inputs: &[crate::InputVar], slot: Slot) -> Result<Option<alloc::boxed::Box<Self>>> {
        let Some(file) = crate::simflags::with_flags(|f| f.csv_input.clone()).filter(|_| !inputs.is_empty()) else {
            return Ok(None);
        };
        let names: Vec<&str> = inputs.iter().map(|v| v.name.as_str()).collect();
        let discrete: Vec<bool> = inputs.iter().map(|v| v.wty == crate::WTy::I32).collect();
        let Some(ext) = ExternalInput::load(&file, &names, &discrete)? else {
            return Ok(None);
        };
        let slots = inputs
            .iter()
            .map(|v| (if slot == Slot::Start { v.start_off } else { v.off }, v.wty))
            .collect();
        Ok(Some(alloc::boxed::Box::new(ExtInputHook {
            ext,
            slots,
            inputs: vec![0.0; inputs.len()],
        })))
    }

    /// The same for the optimizer, whose inputs are real `SimData` indices.
    pub(crate) fn load_reals(
        indices: &[u32],
        names: &[&str],
        real_off: u32,
    ) -> Result<Option<alloc::boxed::Box<Self>>> {
        let Some(file) = crate::simflags::with_flags(|f| f.csv_input.clone()) else {
            return Ok(None);
        };
        let Some(ext) = ExternalInput::load(&file, names, &vec![false; names.len()])? else {
            return Ok(None);
        };
        Ok(Some(alloc::boxed::Box::new(ExtInputHook {
            ext,
            slots: indices.iter().map(|&i| (real_off + i * 8, crate::WTy::F64)).collect(),
            inputs: vec![0.0; indices.len()],
        })))
    }

    /// C's `externalInputUpdate` + `input_function` at time `t`.
    pub(crate) fn apply(&mut self, e: &mut dyn crate::driver::SimEngine, sim_data: u32, t: f64) {
        self.ext.update(t, &mut self.inputs);
        self.write_reals(e, sim_data);
    }

    fn write_reals(&self, e: &mut dyn crate::driver::SimEngine, sim_data: u32) {
        for (off, v) in self.values(Kind::Real) {
            let _ = crate::driver::write_f64(e, sim_data + off, v);
        }
    }

    /// C's `externalInputEvent` at time `t`. Returns the offsets and values of the
    /// discrete inputs.
    pub(crate) fn event(&mut self, e: &mut dyn crate::driver::SimEngine, sim_data: u32, t: f64) -> Vec<(u32, i32)> {
        self.ext.event(t, &mut self.inputs);
        self.write_reals(e, sim_data);
        self.values(Kind::Discrete).map(|(off, v)| (off, v as i32)).collect()
    }

    fn values(&self, kind: Kind) -> impl Iterator<Item = (u32, f64)> + '_ {
        let inputs = self.slots.iter().zip(&self.inputs).zip(&self.ext.kind);
        inputs
            .filter(move |(_, k)| **k == kind)
            .map(|((&(off, _), &v), _)| (off, v))
    }
}

/// The armed hook, consulted by every write of the model clock. A single global
/// for the reason `RES_CTX` is one: runs are serialized per process.
static ACTIVE: core::sync::atomic::AtomicPtr<ExtInputHook> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// C's `externalInputallocate` .. `externalInputFree` bracket. Boxed rather than
/// borrowed because the caller keeps reading the trajectory while it is armed.
pub(crate) struct Armed;

pub(crate) fn arm(hook: &mut alloc::boxed::Box<ExtInputHook>) -> Armed {
    ACTIVE.store(&mut **hook as *mut ExtInputHook, core::sync::atomic::Ordering::Relaxed);
    Armed
}

impl Drop for Armed {
    fn drop(&mut self) {
        ACTIVE.store(core::ptr::null_mut(), core::sync::atomic::Ordering::Relaxed);
    }
}

/// C's `externalInputUpdate` + `input_function`; nothing without `-csvInput`.
pub(crate) fn apply(e: &mut dyn crate::driver::SimEngine, sim_data: u32, t: f64) {
    let hook = ACTIVE.load(core::sync::atomic::Ordering::Relaxed);
    if !hook.is_null() {
        unsafe { (*hook).apply(e, sim_data, t) };
    }
}

/// C's `externalInputEvent` + `input_function`; nothing without `-csvInput`.
pub(crate) fn apply_event(e: &mut dyn crate::driver::SimEngine, sim_data: u32, t: f64) {
    let hook = ACTIVE.load(core::sync::atomic::Ordering::Relaxed);
    if !hook.is_null() {
        for (off, v) in unsafe { (*hook).event(e, sim_data, t) } {
            let _ = crate::driver::write_i32(e, sim_data + off, v);
        }
    }
}

/// The next change of a discrete input after `t`; infinite without `-csvInput`.
pub(crate) fn next_event(t: f64) -> f64 {
    let hook = ACTIVE.load(core::sync::atomic::Ordering::Relaxed);
    if hook.is_null() {
        f64::INFINITY
    } else {
        unsafe { (*hook).ext.next_event(t) }
    }
}

std::thread_local! {
    static STARTS: core::cell::RefCell<Vec<(u32, i32)>> = const { core::cell::RefCell::new(Vec::new()) };
}

/// The start values of the discrete inputs, which `SimData` has no slot for.
pub(crate) fn set_discrete_starts(starts: Vec<(u32, i32)>) {
    STARTS.with(|s| *s.borrow_mut() = starts);
}

pub(crate) fn discrete_starts() -> Vec<(u32, i32)> {
    STARTS.with(|s| s.borrow().clone())
}
