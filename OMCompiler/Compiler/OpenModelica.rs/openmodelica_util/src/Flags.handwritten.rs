// mmtorust-replaces: isSet getConfigValue getConfigBool
// mmtorust-exports: with_config
//
// Flag reads that borrow the global flag arrays.

use super::*;

fn flag_at<A, T>(arr: &metamodelica::Array<A>, index: i32, f: impl FnOnce(&A) -> Result<T>) -> Result<T> {
    match arr.borrow().get((index - 1) as usize) {
        Some(v) => f(v),
        None => Err("Index {} out of bounds for array of length {}"),
    }
}

pub fn isSet(inFlag: DebugFlag) -> Result<bool> {
    crate::Globals::flagsIndex.with(|root| match &*root.borrow() {
        Flag::FLAGS { debugFlags, .. } => flag_at(debugFlags, inFlag.index, |b| Ok(*b)),
        _ => Err("pattern mismatch"),
    })
}

/// Reads the value of a flag in place.
pub fn with_config<T>(flag: &ConfigFlag, f: impl FnOnce(&FlagData) -> Result<T>) -> Result<T> {
    crate::Globals::flagsIndex.with(|root| match &*root.borrow() {
        Flag::FLAGS { configFlags, .. } => flag_at(configFlags, flag.index, f),
        _ => Err("pattern mismatch"),
    })
}

pub fn getConfigValue(inFlag: ConfigFlag) -> Result<FlagData> {
    with_config(&inFlag, |d| Ok(d.clone()))
}

pub fn getConfigBool(inFlag: ConfigFlag) -> Result<bool> {
    with_config(&inFlag, |d| match d {
        FlagData::BOOL_FLAG { data } => Ok(*data),
        _ => Err("pattern mismatch"),
    })
}
