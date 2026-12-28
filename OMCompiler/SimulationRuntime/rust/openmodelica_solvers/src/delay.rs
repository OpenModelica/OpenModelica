//! Port of `SimulationRuntime/c/simulation/solver/delay.c`: one `(time, value)`
//! ring buffer per `delay(...)` expression.
//!
//! Only the buffers, the interpolation and the event search; allocating the
//! state and reporting a model error are the runtime's business.

use crate::MINIMAL_STEP_SIZE;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::omclog;
use crate::{format_e, format_g};

static THROW_HOOK: AtomicUsize = AtomicUsize::new(0);

/// Install C's `raiseStreamPrint` for a delay evaluation: the native runtime
/// raises the error. Unset, the message goes to the log. Either way the
/// evaluation carries on with the caller's value.
pub fn set_throw_hook(f: fn(&str)) {
    THROW_HOOK.store(f as usize, Ordering::Relaxed);
}

fn throw_stream(s: &str) {
    let p = THROW_HOOK.load(Ordering::Relaxed);
    if p == 0 {
        omclog::error(omclog::STDOUT, false, s);
        return;
    }
    let f: fn(&str) = unsafe { core::mem::transmute(p) };
    f(s);
}

/// C `DBL_EPSILON`.
const DBL_EPSILON: f64 = f64::EPSILON;

/// C's `DASSL_STEP_EPS` (`simulation/solver/epsilon.h`).
const DASSL_STEP_EPS: f64 = 1e-13;

/// C `printRingBuffer` with `printDelayBuffer`, minus the element addresses.
fn print_buffer(stream: omclog::Stream, buf: &VecDeque<Row>) {
    if !omclog::active(stream) {
        return;
    }
    omclog::info(stream, true, "Printing ring buffer:");
    for &(t, v) in buf {
        omclog::info!(stream, false, "({},{})", format_e(t), format_e(v));
    }
    omclog::close(stream);
}

/// One `(time, value)` ring-buffer row.
type Row = (f64, f64);

/// The first event in a buffer that is not due yet (C `DELAY_EVENT`).
#[derive(Clone, Copy)]
struct Event {
    /// Infinite for none.
    time: f64,
    /// Infinite if it changes, negative before the first value.
    delay_time: f64,
}

/// What [`DelayState::store`] does with a delayed event that is due (C `DELAY_PHASE`).
#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    /// Keep it until the same value is stored again.
    Continuous,
    /// Keep it, the solver stopped at the event.
    BeforeEvent,
    /// Remove it.
    AfterEvent,
}

/// Per-run delay state: one buffer per delay expression, plus the run start time.
pub struct DelayState {
    buffers: Vec<VecDeque<Row>>,
    events: Vec<Event>,
    pub phase: Phase,
    start_time: f64,
    /// See [`crate::time_scale`].
    scale: f64,
}

/// Greatest row index whose time is `<= time` (C `findTime`). Caller guarantees a
/// non-empty buffer, whose times [`DelayState::store`] keeps nondecreasing.
fn find_time(time: f64, buf: &VecDeque<Row>) -> usize {
    let end = buf.len();
    if time < buf[0].0 {
        return 0;
    }
    // The row is usually near the front: gallop, then bisect `(lo, hi]`.
    let (mut lo, mut step) = (0, 1);
    while lo + step < end && buf[lo + step].0 <= time {
        lo += step;
        step *= 2;
    }
    let mut hi = (lo + step).min(end);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if buf[mid].0 <= time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Whether two adjacent rows are the value before and after an event (C `isEvent`).
fn is_event(prev: f64, cur: f64, scale: f64) -> bool {
    (prev - cur).abs() < (MINIMAL_STEP_SIZE * scale).max(4.0 * DBL_EPSILON * cur.abs())
}

/// Whether the buffer holds an event (two adjacent rows with equal time) at or
/// before `time` (C `searchEvent`).
fn search_event(time: f64, buf: &VecDeque<Row>, scale: f64) -> bool {
    let end = buf.len();
    if end == 0 {
        return false;
    }
    let mut cur = buf[0].0;
    if time < cur {
        return false;
    }
    let mut pos = 0;
    let mut found = false;
    while pos < end - 1 {
        pos += 1;
        let prev = cur;
        cur = buf[pos].0;
        if cur > time {
            break;
        }
        if is_event(prev, cur, scale) {
            found = true;
            break;
        }
    }
    if found {
        print_buffer(omclog::DEBUG, buf);
    }
    found
}

impl DelayState {
    pub fn new(n: usize, start_time: f64, scale: f64) -> Self {
        let mut buffers = Vec::with_capacity(n);
        for _ in 0..n {
            buffers.push(VecDeque::new());
        }
        let none = Event {
            time: f64::INFINITY,
            delay_time: -1.0,
        };
        DelayState {
            buffers,
            events: alloc::vec![none; n],
            phase: Phase::Continuous,
            start_time,
            scale,
        }
    }

    /// The number of delay expressions.
    pub fn count(&self) -> usize {
        self.buffers.len()
    }

    /// The buffers as flat words, for an FMU state.
    pub fn to_words(&self, out: &mut Vec<f64>) {
        out.push(self.start_time);
        out.push(self.scale);
        out.push(self.buffers.len() as f64);
        for b in &self.buffers {
            out.push(b.len() as f64);
            for &(t, v) in b {
                out.push(t);
                out.push(v);
            }
        }
    }

    /// [`DelayState::to_words`]'s inverse.
    pub fn from_words(w: &mut dyn Iterator<Item = f64>) -> Option<Self> {
        let start_time = w.next()?;
        let scale = w.next()?;
        let n = w.next()? as usize;
        let mut buffers = Vec::with_capacity(n.min(w.size_hint().0));
        for _ in 0..n {
            let len = w.next()? as usize;
            let mut b = VecDeque::with_capacity(len.min(w.size_hint().0 / 2));
            for _ in 0..len {
                b.push_back((w.next()?, w.next()?));
            }
            buffers.push(b);
        }
        // The next value that is stored searches the buffer.
        let unknown = Event {
            time: f64::NEG_INFINITY,
            delay_time: -1.0,
        };
        Some(DelayState {
            events: alloc::vec![unknown; buffers.len()],
            phase: Phase::Continuous,
            buffers,
            start_time,
            scale,
        })
    }

    /// Tolerance to compare `time - delay_time`, which is rounded, with a stored
    /// time (C `delayRounding`).
    pub fn rounding(&self, time: f64) -> f64 {
        DBL_EPSILON * self.scale.max(4.0 * time.abs())
    }

    /// The time of the first delayed event after `time`, infinite for none, only for
    /// delays with a constant delay time (C `nextDelayEvent`).
    pub fn next_event(&self, time: f64) -> f64 {
        let after = time + self.rounding(time);
        let due = self.events.iter().map(|e| e.time + e.delay_time);
        due.filter(|t| *t > after).fold(f64::INFINITY, f64::min)
    }

    /// C `updateDelayEvent`: stored events up to the time `due` are due.
    fn update_event(&mut self, idx: usize, delay_time: f64, due: f64) {
        let (buf, event) = (&self.buffers[idx], &mut self.events[idx]);
        if event.delay_time < 0.0 {
            event.delay_time = delay_time;
        } else if event.delay_time != delay_time {
            event.delay_time = f64::INFINITY;
        }
        if event.time > due && event.time <= buf[buf.len() - 1].0 {
            return;
        }
        // Without an event so far, only the last value can be one.
        let first = if event.time == f64::INFINITY { buf.len() - 1 } else { 1 };
        event.time = (first.max(1)..buf.len())
            .find(|&i| buf[i].0 > due && is_event(buf[i - 1].0, buf[i].0, self.scale))
            .map_or(f64::INFINITY, |i| buf[i].0);
    }

    /// C `storeDelayedExpression`.
    pub fn store(&mut self, idx: usize, time: f64, value: f64, delay_time: f64) {
        let due = time - delay_time + self.rounding(time);
        self.store_value(idx, time, value, delay_time, due);
        self.update_event(idx, delay_time, due);
    }

    /// Append `(time, value)`, dropping stale tail rows
    /// and dequeuing rows older than `time - delay_time` (unless an event sits on
    /// that boundary).
    fn store_value(&mut self, idx: usize, time: f64, value: f64, delay_time: f64, due: f64) {
        let (scale, phase) = (self.scale, self.phase);
        let eps = 1e-10 * scale;
        let buf = &mut self.buffers[idx];
        let mut length = buf.len();
        while length > 0 && time < buf[length - 1].0 {
            buf.pop_back();
            length = buf.len();
        }
        if length > 0 {
            let last = buf[length - 1];
            if (last.0 - time).abs() < eps && (last.1 - value).abs() < 1e-10 {
                if phase != Phase::BeforeEvent {
                    let row = find_time(time - delay_time + eps, buf);
                    buf.drain(..row);
                }
                return;
            }
        }
        buf.push_back((time, value));
        let row = find_time(due, buf);
        if row > 0 && (phase == Phase::AfterEvent || !search_event(due, buf, scale)) {
            buf.drain(..row);
        }
        if omclog::active(omclog::DELAY) {
            omclog::info!(
                omclog::DELAY,
                false,
                "storeDelayed[{idx}] ({},{}) position={}",
                format_g(time, 6),
                format_g(value, 6),
                buf.len(),
            );
            print_buffer(omclog::DELAY, buf);
        }
    }

    /// C `delayImpl`: `expr(time - delay_time)` by linear interpolation, with the
    /// pre-start / empty / oldest-value special cases.
    pub fn eval(&self, idx: usize, time: f64, value: f64, delay_time: f64, delay_max: f64) -> f64 {
        let buf = &self.buffers[idx];
        let length = buf.len();
        if omclog::active(omclog::DELAY) {
            omclog::info!(
                omclog::DELAY,
                false,
                "delayImpl: exprNumber = {idx}, exprValue = {}, time = {}, delayTime = {}",
                format_g(value, 6),
                format_g(time, 6),
                format_g(delay_time, 6),
            );
        }
        // C's `assertStreamReturn` guards, `DASSL_STEP_EPS` being 1e-13: the first
        // one that fails is reported and the caller's value is returned.
        if delay_time < 0.0 {
            throw_stream(&alloc::format!(
                "Negative delay requested: delayTime = {}",
                format_g(delay_time, 6)
            ));
            return value;
        }
        if delay_time < DASSL_STEP_EPS * self.scale {
            throw_stream(
                "delayImpl: delayTime is zero or too small.\nOpenModelica doesn't support delay operator with zero delay time.",
            );
            return value;
        }
        if delay_time > delay_max {
            throw_stream(&alloc::format!(
                "Too large delay requested: delayTime = {}, delayMax = {}",
                format_g(delay_time, 6),
                format_g(delay_max, 6)
            ));
            return value;
        }
        if time <= self.start_time {
            return value;
        }
        if length == 0 {
            omclog::info!(
                omclog::EVENTS,
                false,
                "delayImpl: Missing initial value, using argument value {} instead.",
                format_g(value, 6),
            );
            return value;
        }
        if time <= self.start_time + delay_time {
            return buf[0].1;
        }
        let time_stamp = time - delay_time;
        let rounding = self.rounding(time);
        let last = buf[length - 1];
        let (time0, value0, time1, value1);
        if time_stamp > last.0 {
            time0 = last.0;
            value0 = last.1;
            time1 = time;
            value1 = value;
        } else {
            let i = find_time(time_stamp + rounding, buf);
            time0 = buf[i].0;
            value0 = buf[i].1;
            if i + 1 == length {
                return value0;
            }
            time1 = buf[i + 1].0;
            value1 = buf[i + 1].1;
            // No interpolation inside an event that is not due yet
            if is_event(time0, time1, self.scale) {
                return value0;
            }
        }
        if time_stamp <= time0 && time0 <= time_stamp + rounding {
            return value0;
        }
        if time1 == time_stamp {
            return value1;
        }
        let timedif = time1 - time0;
        let dt1 = time_stamp - time0;
        value0 + (value1 - value0) * (dt1 / timedif)
    }

    /// C `delayZeroCrossing`: the wrapped relation's pre g-value, sign-flipped when
    /// a buffered event lies in the `(time - delay_time)` window.
    pub fn zc(&self, idx: usize, time: f64, delay_time: f64, zc_pre: f64) -> f64 {
        let buf = &self.buffers[idx];
        if buf.is_empty() {
            return zc_pre;
        }
        if search_event(time - delay_time + self.rounding(time), buf, self.scale) {
            -zc_pre
        } else {
            zc_pre
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(rows: &[Row]) -> VecDeque<Row> {
        rows.iter().copied().collect()
    }

    #[test]
    fn find_time_brackets() {
        let b = buf(&[(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)]);
        assert_eq!(find_time(-1.0, &b), 0);
        assert_eq!(find_time(0.0, &b), 0);
        assert_eq!(find_time(1.5, &b), 1);
        assert_eq!(find_time(2.0, &b), 2);
        assert_eq!(find_time(9.0, &b), 2);
    }

    #[test]
    fn search_event_finds_duplicate_time() {
        let b = buf(&[(0.0, 1.0), (1.0, 2.0), (1.0, 5.0), (2.0, 6.0)]);
        assert!(!search_event(0.5, &b, 1.0)); // before the event
        assert!(search_event(1.0, &b, 1.0)); // at the event
        assert!(search_event(1.5, &b, 1.0)); // after the event
        let clean = buf(&[(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)]);
        assert!(!search_event(2.0, &clean, 1.0));
    }

    #[test]
    fn eval_interpolates_linearly() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        s.store(0, 0.0, 0.0, 1.0);
        s.store(0, 1.0, 10.0, 1.0);
        s.store(0, 2.0, 20.0, 1.0);
        // at time 2, delay 1 -> value at t=1 == 10
        assert!((s.eval(0, 2.0, 20.0, 1.0, 1e60) - 10.0).abs() < 1e-9);
        // at time 1.5, delay 1 -> value at t=0.5 == 5 (interpolated 0..10)
        assert!((s.eval(0, 1.5, 15.0, 1.0, 1e60) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn eval_pre_start_returns_arg() {
        let s = DelayState::new(1, 0.0, 1.0);
        assert_eq!(s.eval(0, 0.0, 42.0, 1.0, 1e60), 42.0); // time <= start
        assert_eq!(s.eval(0, 0.5, 7.0, 1.0, 1e60), 7.0); // empty buffer
    }

    #[test]
    fn eval_before_delay_window_returns_oldest() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        s.store(0, 0.0, 3.0, 1.0);
        s.store(0, 0.5, 4.0, 1.0);
        // time 0.5 <= start(0) + delay(1) -> oldest value 3
        assert_eq!(s.eval(0, 0.5, 4.0, 1.0, 1e60), 3.0);
    }

    #[test]
    fn zc_flips_on_event() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        s.store(0, 0.0, 3.0, 0.001);
        // event at t=1: value jumps 3 -> 4 at the same time
        s.store(0, 1.0, 3.0, 0.001);
        s.store(0, 1.0, 4.0, 0.001);
        // no event in window (time-delay = 0.5 < 1): unchanged pre value
        assert_eq!(s.zc(0, 0.5, 0.001, 1.0), 1.0);
        // event now inside the window (time-delay = 1.002 - 0.001 > 1.0): flip
        assert_eq!(s.zc(0, 1.002, 0.001, 1.0), -1.0);
    }

    #[test]
    fn next_event_is_a_delay_after_the_jump() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        for (t, v) in [(0.0, 0.0), (0.5, 0.0), (0.5, 5.0), (1.0, 5.0), (1.0, 0.0)] {
            s.store(0, t, v, 1.0);
        }
        assert_eq!(s.next_event(1.0), 1.5);
        s.store(0, 1.5, 0.0, 1.0);
        assert_eq!(s.next_event(1.5), 2.0);
        // a step back in time (rejected step) removes the second jump
        s.store(0, 0.75, 5.0, 1.0);
        assert_eq!(s.next_event(0.75), 1.5);
    }

    #[test]
    fn jump_stays_until_its_event_is_handled() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        for (t, v) in [(0.0, 0.0), (0.5, 0.0), (0.5, 5.0), (1.4, 5.0)] {
            s.store(0, t, v, 1.0);
        }
        s.phase = Phase::BeforeEvent;
        s.store(0, 1.5, 5.0, 1.0);
        s.store(0, 1.5, 5.0, 1.0);
        assert_eq!(s.zc(0, 1.5, 1.0, 1.0), -1.0);
        s.phase = Phase::AfterEvent;
        s.store(0, 1.5, 7.0, 1.0);
        assert_eq!(s.zc(0, 1.5, 1.0, 1.0), 1.0);
        assert_eq!(s.eval(0, 1.5, 7.0, 1.0, 1.0), 5.0);
        assert_eq!(s.next_event(1.5), 2.5);
    }

    #[test]
    fn next_event_needs_a_constant_delay() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        s.store(0, 0.5, 0.0, 1.0);
        s.store(0, 0.5, 5.0, 1.1);
        assert_eq!(s.next_event(0.5), f64::INFINITY);
    }

    #[test]
    fn jump_is_due_in_spite_of_rounding() {
        let mut s = DelayState::new(1, 0.0, 2e-8);
        let jump = 7.500000000000001e-9;
        s.store(0, 0.0, 0.0, 5e-9);
        s.store(0, jump, 0.0, 5e-9);
        s.store(0, jump, 5.0, 5e-9);
        s.store(0, 1.2e-8, 5.0, 5e-9);
        let t = 1.2499999999999999e-8;
        assert!(t - 5e-9 < jump);
        assert_eq!(s.eval(0, t, 5.0, 5e-9, 5e-9), 5.0);
        assert_eq!(s.zc(0, t, 5e-9, 1.0), -1.0);
    }

    #[test]
    fn jump_is_due_with_its_second_row() {
        let mut d = DelayState::new(1, 0.0, 1.0);
        let after = 0.3 + 5e-13;
        for (t, v) in [(0.0, 1.0), (0.3, 1.0), (after, 9.0), (0.4, 9.0)] {
            d.store(0, t, v, 1.0);
        }
        for (t, value, zc) in [(1.3, 1.0, 1.0), (1.3 + 2e-13, 1.0, 1.0), (after + 1.0, 9.0, -1.0)] {
            assert_eq!(d.eval(0, t, 0.0, 1.0, 1.0), value, "{t}");
            assert_eq!(d.zc(0, t, 1.0, 1.0), zc, "{t}");
        }
    }

    #[test]
    fn store_drops_future_rows() {
        let mut s = DelayState::new(1, 0.0, 1.0);
        s.store(0, 0.0, 1.0, 10.0);
        s.store(0, 1.0, 2.0, 10.0);
        s.store(0, 2.0, 3.0, 10.0);
        // a step back in time (rejected step) pops the newer tail rows
        s.store(0, 0.5, 9.0, 10.0);
        let b = &s.buffers[0];
        assert_eq!(b.back().copied(), Some((0.5, 9.0)));
    }
}
