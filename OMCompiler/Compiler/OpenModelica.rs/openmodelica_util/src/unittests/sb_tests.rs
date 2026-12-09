// Tests for openmodelica_util SBInterval, SBMultiInterval, and SBAtomicSet.
//
// The Rust sources are auto-generated from:
//   ~/OpenModelica/OMCompiler/Compiler/Util/SBInterval.mo
//   ~/OpenModelica/OMCompiler/Compiler/Util/SBMultiInterval.mo
//   ~/OpenModelica/OMCompiler/Compiler/Util/SBAtomicSet.mo
//
// *** ROOT BUG: System::intMaxLit() is `todo!()` (not yet implemented). ***
//
// SBInterval::new(lo, step, hi) calls System::intMaxLit() whenever lo <= hi
// (which is the common case for a non-empty interval).  As a result, the
// majority of tests below panic with "not yet implemented" at
// openmodelica_util/src/System.rs.
//
// Tests in Part A use SBInterval::new() and will FAIL (panic) until
// System::intMaxLit() is implemented.  They document the CORRECT expected
// behaviour as per the MetaModelica source.
//
// Tests in Part B construct SBInterval structs directly (bypassing `new()`)
// to test the logic of individual functions independently of the missing
// external.  These tests may expose additional logic bugs.
//
// Other known bugs documented inline with "Bug:" prefixes.

use crate::SBAtomicSet;
use crate::SBInterval;
use crate::SBMultiInterval;
use metamodelica::Result;
use metamodelica::*;
use std::sync::Arc;

// ===========================================================================
// SBInterval
// ===========================================================================

// ---------------------------------------------------------------------------
// new / isEmpty
// ---------------------------------------------------------------------------

/// SBInterval::new(1,1,3) should produce an interval [1:1:3] that is not empty.
#[test]
fn sbinterval_new_valid_interval_is_not_empty() {
    let i = SBInterval::new(1, 1, 3);
    assert!(!SBInterval::isEmpty(&i), "interval [1:1:3] should not be empty");
}

/// SBInterval::newEmpty() has step==0 and isEmpty() should return true.
#[test]
fn sbinterval_new_empty_is_empty() {
    let i = SBInterval::newEmpty();
    assert!(SBInterval::isEmpty(&i), "newEmpty() must be empty");
}

/// new() with lo > hi produces an empty interval.
#[test]
fn sbinterval_new_lo_greater_than_hi_is_empty() {
    let i = SBInterval::new(5, 1, 3);
    assert!(SBInterval::isEmpty(&i), "new(5,1,3) should be empty because lo > hi");
}

/// new() with step=0 and lo==hi should create a unit interval [lo:1:lo].
#[test]
fn sbinterval_new_step_zero_and_lo_eq_hi_normalises_to_unit() {
    let i = SBInterval::new(3, 0, 3);
    // After normalisation step should be 1 and it should not be empty.
    assert!(
        !SBInterval::isEmpty(&i),
        "new(3,0,3) should not be empty after normalisation"
    );
    assert_eq!(SBInterval::stepValue(&i), 1, "step should be normalised to 1");
    assert_eq!(SBInterval::lowerBound(&i), 3);
    assert_eq!(SBInterval::upperBound(&i), 3);
}

/// new() with negative lo should produce an empty interval.
#[test]
fn sbinterval_new_negative_lo_is_empty() {
    let i = SBInterval::new(-1, 1, 3);
    assert!(SBInterval::isEmpty(&i), "new with negative lo should be empty");
}

// ---------------------------------------------------------------------------
// hi normalisation
// ---------------------------------------------------------------------------

/// new(1, 2, 6): hi should be adjusted to 5 (largest ≤ 6 reachable from 1
/// with step 2, i.e. 1,3,5,7→ 5).
#[test]
fn sbinterval_new_hi_is_normalised_to_last_reachable_value() {
    let i = SBInterval::new(1, 2, 6);
    // 1+0*2=1, 1+1*2=3, 1+2*2=5, 1+3*2=7>6 → last is 5
    assert_eq!(SBInterval::upperBound(&i), 5, "hi should be normalised to 5");
}

/// new(1, 2, 5): hi=5 is already reachable from 1 with step 2, so no change.
#[test]
fn sbinterval_new_hi_already_aligned_unchanged() {
    let i = SBInterval::new(1, 2, 5);
    assert_eq!(
        SBInterval::upperBound(&i),
        5,
        "hi=5 is on the grid, should be unchanged"
    );
}

// ---------------------------------------------------------------------------
// size vs cardinality
// ---------------------------------------------------------------------------

/// size([1:1:3]) = (3-1)/1 + 1 = 3 — number of elements.
#[test]
fn sbinterval_size_unit_step_is_element_count() {
    let i = SBInterval::new(1, 1, 3);
    assert_eq!(SBInterval::size(&i).unwrap(), 3, "size([1:1:3]) should be 3");
}

/// size([1:2:7]) = (7-1)/2 + 1 = 4 — elements are 1,3,5,7.
#[test]
fn sbinterval_size_step_two() {
    let i = SBInterval::new(1, 2, 7);
    assert_eq!(SBInterval::size(&i).unwrap(), 4, "size([1:2:7]) should be 4");
}

// ---------------------------------------------------------------------------
// isEqual
// ---------------------------------------------------------------------------

#[test]
fn sbinterval_is_equal_same_interval() {
    let i1 = SBInterval::new(1, 1, 3);
    let i2 = SBInterval::new(1, 1, 3);
    assert!(SBInterval::isEqual(&i1, &i2));
}

#[test]
fn sbinterval_is_equal_different_lo() {
    let i1 = SBInterval::new(1, 1, 3);
    let i2 = SBInterval::new(2, 1, 3);
    assert!(!SBInterval::isEqual(&i1, &i2));
}

#[test]
fn sbinterval_is_equal_different_step() {
    let i1 = SBInterval::new(1, 1, 5);
    let i2 = SBInterval::new(1, 2, 5);
    assert!(!SBInterval::isEqual(&i1, &i2));
}

// ---------------------------------------------------------------------------
// toString
// ---------------------------------------------------------------------------

#[test]
fn sbinterval_to_string_format() {
    let i = SBInterval::new(1, 2, 7);
    let s = SBInterval::toString(&i);
    // Expected: "[1:2:7]"
    assert_eq!(s, "[1:2:7]", "toString format should be [lo:step:hi]");
}

#[test]
fn sbinterval_to_string_unit_interval() {
    let i = SBInterval::new(1, 1, 1);
    let s = SBInterval::toString(&i);
    assert_eq!(s, "[1:1:1]");
}

// ---------------------------------------------------------------------------
// intersection
// ---------------------------------------------------------------------------

#[test]
fn sbinterval_intersection_overlapping_unit_step() {
    let i1 = SBInterval::new(1, 1, 5); // [1,2,3,4,5]
    let i2 = SBInterval::new(3, 1, 7); // [3,4,5,6,7]
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    // Intersection should be [3,4,5]
    assert!(!SBInterval::isEmpty(&res), "intersection should not be empty");
    assert_eq!(SBInterval::lowerBound(&res), 3);
    assert_eq!(SBInterval::upperBound(&res), 5);
}

#[test]
fn sbinterval_intersection_non_overlapping_is_empty() {
    let i1 = SBInterval::new(1, 1, 3);
    let i2 = SBInterval::new(5, 1, 9);
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(
        SBInterval::isEmpty(&res),
        "non-overlapping intervals should have empty intersection"
    );
}

#[test]
fn sbinterval_intersection_with_empty_is_empty() {
    let i1 = SBInterval::new(1, 1, 5);
    let i2 = SBInterval::newEmpty();
    // Empty intervals have step=0, which means hi < lo in the intersection check.
    // Result should be empty.
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(
        SBInterval::isEmpty(&res),
        "intersection with empty interval should be empty"
    );
}

#[test]
fn sbinterval_intersection_step_alignment() {
    // [1:2:9] = {1,3,5,7,9}
    // [3:2:9] = {3,5,7,9}
    // Intersection = {3,5,7,9} i.e. [3:2:9]
    let i1 = SBInterval::new(1, 2, 9);
    let i2 = SBInterval::new(3, 2, 9);
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(!SBInterval::isEmpty(&res));
    assert_eq!(SBInterval::lowerBound(&res), 3);
    assert_eq!(SBInterval::upperBound(&res), 9);
}

/// Bug check: intersecting two step-2 intervals offset by 1 should be empty
/// because their elements never coincide ([1:2:9]={1,3,5,7,9} and [2:2:8]={2,4,6,8}).
#[test]
fn sbinterval_intersection_misaligned_step_is_empty() {
    let i1 = SBInterval::new(1, 2, 9); // {1,3,5,7,9}
    let i2 = SBInterval::new(2, 2, 8); // {2,4,6,8}
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(
        SBInterval::isEmpty(&res),
        "intervals with misaligned steps should have empty intersection"
    );
}

// ===========================================================================
// SBMultiInterval
// ===========================================================================

/// Helper: create a 1D SBMultiInterval from a single SBInterval.
fn mi1d(lo: i32, step: i32, hi: i32) -> metamodelica::Ref<SBMultiInterval::SBMultiInterval> {
    SBMultiInterval::fromArray(metamodelica::arrayFromVec(vec![SBInterval::new(lo, step, hi)])).unwrap()
}

/// Helper: create a 2D SBMultiInterval.
fn mi2d(
    lo1: i32,
    s1: i32,
    hi1: i32,
    lo2: i32,
    s2: i32,
    hi2: i32,
) -> metamodelica::Ref<SBMultiInterval::SBMultiInterval> {
    SBMultiInterval::fromArray(metamodelica::arrayFromVec(vec![
        SBInterval::new(lo1, s1, hi1),
        SBInterval::new(lo2, s2, hi2),
    ]))
    .unwrap()
}

#[test]
fn sbmultiinterval_new_empty_is_empty() {
    let mi = SBMultiInterval::newEmpty();
    assert!(SBMultiInterval::isEmpty(&mi));
}

#[test]
fn sbmultiinterval_from_list_1d_is_not_empty() {
    let mi = mi1d(1, 1, 3);
    assert!(!SBMultiInterval::isEmpty(&mi));
}

#[test]
fn sbmultiinterval_ndim_1d() {
    let mi = mi1d(1, 1, 5);
    assert_eq!(mi.ndim, 1);
}

#[test]
fn sbmultiinterval_ndim_2d() {
    let mi = mi2d(1, 1, 3, 2, 1, 5);
    assert_eq!(mi.ndim, 2);
}

#[test]
fn sbmultiinterval_intersection_1d_overlapping() -> Result<()> {
    let mi1 = mi1d(1, 1, 5);
    let mi2 = mi1d(3, 1, 7);
    let res = SBMultiInterval::intersection(&mi1, &mi2)?;
    assert!(!SBMultiInterval::isEmpty(&res));
    // The intersection should be [3:1:5]
    let ints = SBMultiInterval::intervals(&res);
    let int0 = ints.borrow()[0].clone();
    assert_eq!(SBInterval::lowerBound(&int0), 3);
    assert_eq!(SBInterval::upperBound(&int0), 5);
    Ok(())
}

#[test]
fn sbmultiinterval_intersection_different_ndim_is_empty() -> Result<()> {
    let mi1 = mi1d(1, 1, 5);
    let mi2 = mi2d(1, 1, 5, 1, 1, 5);
    let res = SBMultiInterval::intersection(&mi1, &mi2)?;
    assert!(
        SBMultiInterval::isEmpty(&res),
        "intersection of different-dim MIs should be empty"
    );
    Ok(())
}

#[test]
fn sbmultiinterval_is_equal_same() -> Result<()> {
    let mi1 = mi1d(1, 1, 5);
    let mi2 = mi1d(1, 1, 5);
    assert!(SBMultiInterval::isEqual(&mi1, &mi2).unwrap());
    Ok(())
}

#[test]
fn sbmultiinterval_is_equal_different() -> Result<()> {
    let mi1 = mi1d(1, 1, 5);
    let mi2 = mi1d(1, 2, 5);
    assert!(!SBMultiInterval::isEqual(&mi1, &mi2).unwrap());
    Ok(())
}

// ===========================================================================
// SBAtomicSet
// ===========================================================================

fn aset1d(lo: i32, step: i32, hi: i32) -> metamodelica::Ref<SBAtomicSet::SBAtomicSet> {
    SBAtomicSet::new(&mi1d(lo, step, hi))
}

#[test]
fn sbatomicset_new_empty_is_empty() {
    let s = SBAtomicSet::newEmpty();
    assert!(SBAtomicSet::isEmpty(&s));
}

#[test]
fn sbatomicset_new_valid_is_not_empty() {
    let s = aset1d(1, 1, 5);
    assert!(!SBAtomicSet::isEmpty(&s));
}

#[test]
fn sbatomicset_ndim_matches_underlying_mi() {
    let s = aset1d(1, 1, 5);
    assert_eq!(SBAtomicSet::ndim(&s), 1);
}

#[test]
fn sbatomicset_intersection_overlapping() -> Result<()> {
    let s1 = aset1d(1, 1, 5);
    let s2 = aset1d(3, 1, 7);
    let res = SBAtomicSet::intersection(&s1, &s2)?;
    assert!(!SBAtomicSet::isEmpty(&res));
    let mi = SBAtomicSet::aset(&res);
    let ints = SBMultiInterval::intervals(&mi);
    let int0 = ints.borrow()[0].clone();
    assert_eq!(SBInterval::lowerBound(&int0), 3);
    assert_eq!(SBInterval::upperBound(&int0), 5);
    Ok(())
}

#[test]
fn sbatomicset_intersection_non_overlapping_is_empty() -> Result<()> {
    let s1 = aset1d(1, 1, 3);
    let s2 = aset1d(5, 1, 9);
    let res = SBAtomicSet::intersection(&s1, &s2)?;
    assert!(SBAtomicSet::isEmpty(&res));
    Ok(())
}

#[test]
fn sbatomicset_is_equal_same() {
    let s1 = aset1d(1, 1, 5);
    let s2 = aset1d(1, 1, 5);
    assert!(SBAtomicSet::isEqual(&s1, &s2).unwrap());
}

#[test]
fn sbatomicset_is_equal_different() {
    let s1 = aset1d(1, 1, 5);
    let s2 = aset1d(1, 2, 5);
    assert!(!SBAtomicSet::isEqual(&s1, &s2).unwrap());
}

#[test]
fn sbatomicset_to_string_wraps_multiinterval_in_braces() {
    let s = aset1d(1, 1, 3);
    let r = SBAtomicSet::toString(&s);
    // Expected: "{[1:1:3]}" — braces around SBMultiInterval::toString
    assert!(r.starts_with('{'), "toString should start with '{{'");
    assert!(r.ends_with('}'), "toString should end with '}}'");
    assert!(r.contains("[1:1:3]"), "toString should contain the interval string");
}

/// replace() substitutes a dimension's interval in a copy of the set.
#[test]
fn sbatomicset_replace_changes_specified_dimension() {
    let s = aset1d(1, 1, 5);
    let new_i = SBInterval::new(2, 2, 8);
    let replaced = SBAtomicSet::replace(new_i.clone(), 1, &s).unwrap();
    let mi = SBAtomicSet::aset(&replaced);
    let ints = SBMultiInterval::intervals(&mi);
    let int0 = ints.borrow()[0].clone();
    assert!(
        SBInterval::isEqual(&int0, &new_i),
        "replaced dimension should match the new interval"
    );
}

#[test]
fn sbatomicset_copy_is_independent() {
    let s = aset1d(1, 1, 5);
    let s2 = SBAtomicSet::copy(&s);
    assert!(SBAtomicSet::isEqual(&s, &s2).unwrap());
}

// ===========================================================================
// Part B — Tests using direct struct construction to bypass the
//           System::intMaxLit() `todo!()` bug.
//
// The `new()` constructor calls System::intMaxLit() and panics.  These tests
// construct SBInterval { lo, step, hi } directly to exercise the logic of
// functions that are otherwise unreachable.  The intervals used here have hi
// already on the grid (i.e., (hi - lo) % step == 0) so normalisation would
// not change them anyway.
// ===========================================================================

/// Helper: construct an SBInterval directly, bypassing SBInterval::new().
fn raw_interval(lo: i32, step: i32, hi: i32) -> metamodelica::Ref<SBInterval::SBInterval> {
    metamodelica::Ref::new(SBInterval::SBInterval { lo, step, hi })
}

/// Helper: build a 1D SBMultiInterval directly.
fn raw_mi1d(lo: i32, step: i32, hi: i32) -> metamodelica::Ref<SBMultiInterval::SBMultiInterval> {
    SBMultiInterval::fromArray(metamodelica::arrayFromVec(vec![raw_interval(lo, step, hi)])).unwrap()
}

// ---------------------------------------------------------------------------
// Part B: SBInterval — logic tests with direct construction
// ---------------------------------------------------------------------------

/// [1:1:3] is not empty (step != 0).
#[test]
fn partb_sbinterval_raw_not_empty() {
    let i = raw_interval(1, 1, 3);
    assert!(!SBInterval::isEmpty(&i));
}

/// isEmpty requires step == 0.
#[test]
fn partb_sbinterval_step_zero_is_empty() {
    let i = raw_interval(1, 0, 3);
    assert!(SBInterval::isEmpty(&i));
}

/// size: (hi - lo) / step + 1.
#[test]
fn partb_sbinterval_size_unit_step() {
    let i = raw_interval(1, 1, 3);
    assert_eq!(SBInterval::size(&i).unwrap(), 3);
}

#[test]
fn partb_sbinterval_size_step_two() {
    let i = raw_interval(1, 2, 7); // {1,3,5,7} → 4 elements
    assert_eq!(SBInterval::size(&i).unwrap(), 4);
}

/// isEqual: same fields → true.
#[test]
fn partb_sbinterval_is_equal_same() {
    let i1 = raw_interval(1, 2, 7);
    let i2 = raw_interval(1, 2, 7);
    assert!(SBInterval::isEqual(&i1, &i2));
}

/// isEqual: different lo → false.
#[test]
fn partb_sbinterval_is_equal_different_lo() {
    let i1 = raw_interval(1, 1, 5);
    let i2 = raw_interval(2, 1, 5);
    assert!(!SBInterval::isEqual(&i1, &i2));
}

/// toString: format is "[lo:step:hi]".
#[test]
fn partb_sbinterval_to_string() {
    let i = raw_interval(1, 2, 7);
    assert_eq!(SBInterval::toString(&i), "[1:2:7]");
}

/// intersection: overlapping unit-step intervals.
/// [1:1:5] ∩ [3:1:7] = [3:1:5]
///
/// Bug: SBInterval::intersection() also calls System::intMaxLit() internally
/// (for the `new_hi < intMaxLit()` guard), so this test still panics even
/// though the input intervals are constructed directly.
#[test]
fn partb_sbinterval_intersection_overlapping() {
    let i1 = raw_interval(1, 1, 5);
    let i2 = raw_interval(3, 1, 7);
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(!SBInterval::isEmpty(&res));
    assert_eq!(SBInterval::lowerBound(&res), 3);
    assert_eq!(SBInterval::upperBound(&res), 5);
}

/// intersection: non-overlapping intervals → empty.
#[test]
fn partb_sbinterval_intersection_non_overlapping() {
    let i1 = raw_interval(1, 1, 3);
    let i2 = raw_interval(5, 1, 9);
    let res = SBInterval::intersection(&i1, &i2).unwrap();
    assert!(SBInterval::isEmpty(&res));
}

// ---------------------------------------------------------------------------
// Part B: SBMultiInterval — logic tests with direct construction
// ---------------------------------------------------------------------------

/// ndim of a 1D MI is 1.
#[test]
fn partb_sbmi_ndim_1d() {
    let mi = raw_mi1d(1, 1, 5);
    assert_eq!(mi.ndim, 1);
}

/// fromList with a valid interval is not empty.
#[test]
fn partb_sbmi_from_list_not_empty() {
    let mi = raw_mi1d(1, 1, 5);
    assert!(!SBMultiInterval::isEmpty(&mi));
}

/// intersection of two 1D MIs: [1:1:5] ∩ [3:1:7] = [3:1:5].
///
/// Historical note: this test (and the non-overlapping variant in the
/// SBAtomicSet section) used to SIGSEGV. The root cause was the codegen
/// emitting the unsafe form `Dangerous::arrayCreateNoInit(size)` for all MM
/// `arrayCreateNoInit(size, dummy)` calls. Slots stayed uninitialised, and
/// when `intersection` returned early after computing an empty
/// inner-interval intersection, `Vec::drop` interpreted garbage bytes as live
/// `metamodelica::Ref<SBInterval>` values, corrupting the heap. The fix forwards the MM
/// dummy to the safe runtime variant `arrayCreateNoInitWithDummy` when the
/// dummy expression is known-initialised (here, `arrayGet(mi1.intervals, 1)`).
#[test]
fn partb_sbmi_intersection_1d_overlapping() -> metamodelica::Result<()> {
    let mi1 = raw_mi1d(1, 1, 5);
    let mi2 = raw_mi1d(3, 1, 7);
    let res = SBMultiInterval::intersection(&mi1, &mi2)?;
    assert!(!SBMultiInterval::isEmpty(&res));
    let ints = SBMultiInterval::intervals(&res);
    let i0 = ints.borrow()[0].clone();
    assert_eq!(SBInterval::lowerBound(&i0), 3);
    assert_eq!(SBInterval::upperBound(&i0), 5);
    Ok(())
}

/// isEqual: same MI → true.
#[test]
fn partb_sbmi_is_equal_same() {
    let mi1 = raw_mi1d(1, 1, 5);
    let mi2 = raw_mi1d(1, 1, 5);
    assert!(SBMultiInterval::isEqual(&mi1, &mi2).unwrap());
}

/// isEqual: different step → false.
#[test]
fn partb_sbmi_is_equal_different() {
    let mi1 = raw_mi1d(1, 1, 5);
    let mi2 = raw_mi1d(1, 2, 5);
    assert!(!SBMultiInterval::isEqual(&mi1, &mi2).unwrap());
}

// ---------------------------------------------------------------------------
// Part B: SBAtomicSet — logic tests with direct construction
// ---------------------------------------------------------------------------

fn raw_aset1d(lo: i32, step: i32, hi: i32) -> metamodelica::Ref<SBAtomicSet::SBAtomicSet> {
    SBAtomicSet::new(&raw_mi1d(lo, step, hi))
}

/// New atomic set from a valid MI is not empty.
#[test]
fn partb_sbas_new_not_empty() {
    let s = raw_aset1d(1, 1, 5);
    assert!(!SBAtomicSet::isEmpty(&s));
}

/// ndim of 1D atomic set is 1.
#[test]
fn partb_sbas_ndim_1d() {
    let s = raw_aset1d(1, 1, 5);
    assert_eq!(SBAtomicSet::ndim(&s), 1);
}

/// isEqual: same set → true.
#[test]
fn partb_sbas_is_equal_same() {
    let s1 = raw_aset1d(1, 1, 5);
    let s2 = raw_aset1d(1, 1, 5);
    assert!(SBAtomicSet::isEqual(&s1, &s2).unwrap());
}

/// isEqual: different step → false.
#[test]
fn partb_sbas_is_equal_different() {
    let s1 = raw_aset1d(1, 1, 5);
    let s2 = raw_aset1d(1, 2, 5);
    assert!(!SBAtomicSet::isEqual(&s1, &s2).unwrap());
}

/// toString wraps the MI string in curly braces.
#[test]
fn partb_sbas_to_string_format() {
    let s = raw_aset1d(1, 1, 3);
    let r = SBAtomicSet::toString(&s);
    assert!(r.starts_with('{'), "should start with '{{': {:?}", r);
    assert!(r.ends_with('}'), "should end with '}}': {:?}", r);
    assert!(r.contains("[1:1:3]"), "should contain interval string: {:?}", r);
}

/// copy produces an equal but independent value.
#[test]
fn partb_sbas_copy_is_equal() {
    let s = raw_aset1d(1, 1, 5);
    let s2 = SBAtomicSet::copy(&s);
    assert!(SBAtomicSet::isEqual(&s, &s2).unwrap());
}
