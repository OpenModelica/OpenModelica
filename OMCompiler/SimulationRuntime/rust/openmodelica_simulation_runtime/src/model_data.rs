//! C's `read_input` + `allocModelDataVars`: fills `MODEL_DATA` from the model's
//! `<prefix>_init.bin`, read into attribute maps by `init_bin`.
//!
//! The generated C carries only the counts of *array* variables; the names,
//! attributes, start values and alias structure live in the init file. This is
//! the same read as C's, with the same defaults and the same ordering (`rSta`,
//! `rDer`, `rAlg`, then the parameters), so a model sees identical `modelData`
//! under either runtime.

use core::ffi::{c_char, c_int, c_long, c_void};
use std::borrow::Cow;
use std::collections::HashMap;

use omc_init as init;

use crate::abi::*;

/// One `<ScalarVariable>`: its attributes as the text C's expat handler reads,
/// the element's own, the typed child's (`<Real start=".."/>`) and the
/// `<Dimension>` entries.
pub struct XmlVar {
    var: init::Variable,
    /// The start value `-override` gave.
    start: Option<String>,
}

impl XmlVar {
    pub fn new(var: init::Variable) -> Self {
        XmlVar { var, start: None }
    }

    /// The text of attribute `key`, "" where C's reader finds none.
    pub fn get(&self, key: &str) -> Cow<'_, str> {
        let v = &self.var;
        let flag = |f: u16| Cow::Borrowed(if v.has(f) { "true" } else { "false" });
        let given = |b: bool, s: &'static str| Cow::Borrowed(if b { s } else { "" });
        let values = |values: &[init::Value]| match values.is_empty() {
            true => Cow::Borrowed(""),
            false => Cow::Owned(init::values_plain_text(values, v.has(init::ARRAY))),
        };
        match key {
            "name" => Cow::Borrowed(&v.name),
            "description" => Cow::Borrowed(&v.description),
            "fileName" => Cow::Borrowed(&v.file_name),
            "unit" => Cow::Borrowed(&v.unit),
            "displayUnit" => Cow::Borrowed(&v.display_unit),
            "declaredType" if v.base_type == init::ENUMERATION => Cow::Borrowed(&v.declared_type),
            "valueReference" => Cow::Owned(v.value_reference.to_string()),
            "alias" => Cow::Borrowed(["noAlias", "alias", "negatedAlias"][v.alias as usize]),
            "aliasVariable" if v.alias != init::NO_ALIAS => Cow::Borrowed(&v.alias_variable),
            "inputIndex" if v.input_index != -1 => Cow::Owned(v.input_index.to_string()),
            "classIndex" => Cow::Owned(v.class_index.max(0).to_string()),
            "classType" => Cow::Borrowed(init::CLASS_TYPES[v.class_type as usize]),
            "startLine" => Cow::Owned(v.start_line.to_string()),
            "startColumn" => Cow::Owned(v.start_column.to_string()),
            "endLine" => Cow::Owned(v.end_line.to_string()),
            "endColumn" => Cow::Owned(v.end_column.to_string()),
            "variability" => Cow::Borrowed(init::VARIABILITY[v.variability as usize]),
            "causality" => Cow::Borrowed(init::CAUSALITY[v.causality as usize]),
            "hideResult" => Cow::Borrowed(["", "false", "true"][v.hide_result as usize]),
            "isDiscrete" => flag(init::DISCRETE),
            "isValueChangeable" => flag(init::VALUE_CHANGEABLE),
            "isProtected" => flag(init::PROTECTED),
            "isEncrypted" => flag(init::ENCRYPTED),
            "initNonlinear" => flag(init::INIT_NONLINEAR),
            "fileWritable" => flag(init::FILE_WRITABLE),
            "startFromEquation" => given(v.has(init::START_FROM_EQUATION), "true"),
            "fixed" if v.base_type != init::EXTERNAL_OBJECT => flag(init::FIXED),
            "useNominal" if v.base_type == init::REAL => flag(init::USE_NOMINAL),
            "relativeQuantity" => given(v.base_type == init::REAL && v.has(init::RELATIVE_QUANTITY), "true"),
            "num_dimensions" if !v.dimensions.is_empty() => Cow::Owned(v.dimensions.len().to_string()),
            "start" => match &self.start {
                Some(s) => Cow::Borrowed(s),
                None => values(&v.start),
            },
            "min" => values(&v.min),
            "max" => values(&v.max),
            "nominal" => values(&v.nominal),
            _ => match key.strip_prefix("dim-").and_then(|k| k.split_once('-')) {
                Some((i, which)) => {
                    let d = i
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| v.dimensions.get(i.wrapping_sub(1)));
                    match (d, which) {
                        (Some(init::Dimension::Size(n)), "start") => Cow::Owned(n.to_string()),
                        (Some(init::Dimension::ValueReference(r)), "valueReference") => Cow::Owned(r.to_string()),
                        _ => Cow::Borrowed(""),
                    }
                }
                None => Cow::Borrowed(""),
            },
        }
    }

    /// `-override`'s start value.
    fn set_start(&mut self, value: String) {
        self.start = Some(value);
    }

    /// The typed values of `start`, `min`, `max` or `nominal`; `None` for an
    /// overridden start, which is text.
    fn values(&self, key: &str) -> Option<&[init::Value]> {
        match key {
            "start" if self.start.is_some() => None,
            "start" => Some(&self.var.start),
            "min" => Some(&self.var.min),
            "max" => Some(&self.var.max),
            "nominal" => Some(&self.var.nominal),
            _ => None,
        }
    }

    /// The values of `key` as `typed` converts them, where it converts them
    /// all; else the text C's reader parses.
    fn typed<T>(&self, key: &str, typed: impl Fn(&init::Value) -> Option<T>) -> Result<Vec<T>, Cow<'_, str>> {
        self.values(key)
            .and_then(|values| values.iter().map(typed).collect())
            .ok_or_else(|| self.get(key))
    }
}

/// What the init file says, grouped the way C's `read_input` consumes it. The
/// default is what an FMU has instead: its `resources/<prefix>_init.bin`
/// (util/omc_fmu_init.c) fills `MODEL_DATA` directly.
#[derive(Default)]
pub struct InitXml {
    /// Per `classType` of `CLASS_TYPES` its variables, each at its `classIndex`.
    pub groups: [Vec<Option<XmlVar>>; init::CLASS_TYPES.len()],
    /// The `fmiModelDescription` attributes.
    pub md: HashMap<String, String>,
    /// The `DefaultExperiment` attributes.
    pub experiment: HashMap<String, String>,
    /// The literals of each enumeration type of `TypeDefinitions`.
    pub enumerations: HashMap<String, Vec<String>>,
}

impl InitXml {
    pub fn group(&self, class_type: &str) -> &[Option<XmlVar>] {
        match init::CLASS_TYPES.iter().position(|c| *c == class_type) {
            Some(k) => &self.groups[k],
            None => &[],
        }
    }
    pub fn md(&self, key: &str) -> &str {
        self.md.get(key).map_or("", |s| s.as_str())
    }
    pub fn experiment(&self, key: &str) -> &str {
        self.experiment.get(key).map_or("", |s| s.as_str())
    }
    /// The enumeration type a variable declares, if it has one.
    pub fn enumeration(&self, class_type: &str, index: usize) -> Option<openmodelica_sim_meta::Enumeration> {
        let v = self.group(class_type).get(index)?.as_ref()?;
        let name = v.get("declaredType");
        let literals = self.enumerations.get(&*name)?.clone();
        Some(openmodelica_sim_meta::Enumeration {
            name: name.into_owned(),
            literals,
        })
    }
}

/// C's `read_input`: the file `-f` names, else `<prefix>_init.bin` in
/// `-inputPath`, the FMU's resources or the working directory.
pub fn load_init(md: &MODEL_DATA) -> Result<InitXml, String> {
    let file = read_init_file(md)?;
    crate::support::set_static_data(&file);
    Ok(crate::init_bin::convert(file))
}

/// The file `-f` names, else `<prefix>_init.bin` in `-inputPath`, the FMU's
/// resources or the working directory.
pub fn init_file_path(md: &MODEL_DATA) -> String {
    let prefix = cstr(md.modelFilePrefix);
    let flag =
        |ix: usize| unsafe { (crate::support::omc_flag[ix] != 0).then(|| cstr(crate::support::omc_flagValue[ix])) };
    flag(FLAG_F).unwrap_or_else(|| match flag(FLAG_INPUT_PATH) {
        Some(dir) => format!("{dir}/{prefix}_init.bin"),
        None if !md.resourcesDir.is_null() => format!("{}/{prefix}_init.bin", cstr(md.resourcesDir)),
        None => format!("{prefix}_init.bin"),
    })
}

pub fn read_init_file(md: &MODEL_DATA) -> Result<omc_init::InitFile, String> {
    let path = init_file_path(md);
    crate::equation_info::set_init_file(&path);
    let init = omc_init::InitFile::read(&path)?;
    let model_guid = cstr(md.modelGUID);
    if init.model.guid != model_guid {
        return Err(format!(
            "GUID: {} from input data file does not match the GUID compiled in the model: {model_guid}",
            init.model.guid
        ));
    }
    Ok(init)
}

// ---------------------------------------------------------------------------
// Value readers, matching `read_value_*` in simulation_input_xml.c.
// ---------------------------------------------------------------------------

pub fn read_real(s: &str, default: f64) -> f64 {
    match s {
        "" => default,
        "true" => 1.0,
        "false" => 0.0,
        _ => s.parse().unwrap_or(default),
    }
}

/// C's `read_value_long`, an `atol`: the leading integer of the text, so an
/// Integer written as `2.0` reads 2 and anything else 0. A value outside 32 bits
/// keeps its low 32 bits, as C's conversion of the `long` does.
pub fn read_long(s: &str, default: modelica_integer) -> modelica_integer {
    match s {
        "" => default,
        "true" => 1,
        "false" => 0,
        _ => {
            let t = s.trim_start();
            let end = t
                .char_indices()
                .take_while(|&(i, c)| c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))
                .map(|(i, c)| i + c.len_utf8())
                .last()
                .unwrap_or(0);
            t[..end].parse::<i64>().map_or(0, |v| v as modelica_integer)
        }
    }
}

pub fn read_bool(s: &str) -> c_int {
    (s == "true" || s == "1") as c_int
}

/// C's `REAL_MIN`/`REAL_MAX` attribute defaults.
const REAL_MIN: f64 = -f64::MAX;
const REAL_MAX: f64 = f64::MAX;
const INTEGER_MIN: modelica_integer = modelica_integer::MIN;
const INTEGER_MAX: modelica_integer = modelica_integer::MAX;

// ---------------------------------------------------------------------------
// Allocation helpers.
// ---------------------------------------------------------------------------

pub(crate) fn calloc<T>(n: usize) -> *mut T {
    unsafe { libc::calloc(n.max(1), core::mem::size_of::<T>()) as *mut T }
}

/// A NUL-terminated copy the C side keeps forever (`omc_strdup` in the C reader).
pub(crate) fn strdup(s: &str) -> *const c_char {
    let c = std::ffi::CString::new(s).unwrap_or_default();
    unsafe { libc::strdup(c.as_ptr()) }
}

/// A one-dimensional attribute array holding `values`.
/// Allocated by C's `simple_alloc_1d_<type>_array`, so that the generated code
/// can release and reallocate it, e.g. when it evaluates a bound attribute.
pub(crate) fn fill_array<T: Copy>(out: &mut base_array_t, values: &[T], alloc: AllocArray) {
    unsafe { alloc(out, values.len() as c_int) };
    let data = out.data as *mut T;
    for (i, v) in values.iter().enumerate() {
        unsafe { *data.add(i) = *v };
    }
}

/// `read_array_var_real`: a whitespace-separated value list, or one default.
fn read_array_real(out: &mut real_array, v: &XmlVar, key: &str, default: f64) {
    let values = match v.typed(key, |x| match x {
        init::Value::Real(r) => Some(*r),
        init::Value::Integer(i) => Some(*i as f64),
        init::Value::Boolean(b) => Some(*b as i32 as f64),
        init::Value::String(_) => None,
    }) {
        Ok(values) => values,
        Err(s) => s.split_whitespace().map(|t| read_real(t, default)).collect(),
    };
    let values = if values.is_empty() { vec![default] } else { values };
    fill_array(out, &values, simple_alloc_1d_real_array);
}

/// `read_array_var_integer`: a whitespace-separated value list, or one default.
fn read_array_integer(out: &mut integer_array, v: &XmlVar, key: &str, default: modelica_integer) {
    let values = match v.typed(key, |x| match x {
        init::Value::Integer(i) => Some(*i as modelica_integer),
        init::Value::Boolean(b) => Some(*b as modelica_integer),
        _ => None,
    }) {
        Ok(values) => values,
        Err(s) => s.split_whitespace().map(|t| read_long(t, default)).collect(),
    };
    let values = if values.is_empty() { vec![default] } else { values };
    fill_array(out, &values, simple_alloc_1d_integer_array);
}

/// `read_array_var_boolean`: a whitespace-separated value list, or `false`.
fn read_array_boolean(out: &mut boolean_array, v: &XmlVar) {
    let values = match v.typed("start", |x| match x {
        init::Value::Boolean(b) => Some(*b as modelica_boolean),
        _ => None,
    }) {
        Ok(values) => values,
        Err(s) => s.split_whitespace().map(read_bool).collect(),
    };
    let values = if values.is_empty() { vec![0] } else { values };
    fill_array(out, &values, simple_alloc_1d_boolean_array);
}

/// `read_quoted_str`: the values of `"a" "b c"`, `None` unless `s` is such a
/// list. A quote only closes a value at the end of `s` or before the next
/// opening quote, as quotes inside a value aren't escaped.
fn read_quoted(s: &str) -> Option<Vec<&str>> {
    let b = s.as_bytes();
    let skip = |mut i: usize| {
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        i
    };
    let mut values = Vec::new();
    let mut pos = skip(0);
    while pos < b.len() {
        if b[pos] != b'"' {
            return None;
        }
        let begin = pos + 1;
        let end = (begin..b.len()).find(|&j| {
            let after = skip(j + 1);
            b[j] == b'"' && (after == b.len() || (b[after] == b'"' && after > j + 1))
        })?;
        values.push(&s[begin..end]);
        pos = skip(end + 1);
    }
    Some(values)
}

/// `read_array_var_string`: a scalar's value is `s` itself, an array's a list
/// of quoted values or one unquoted value for all elements.
fn read_array_string(out: &mut string_array, s: &str, is_scalar: bool) {
    let values = if is_scalar {
        None
    } else {
        read_quoted(s).filter(|v| !v.is_empty())
    };
    let values: Vec<modelica_string> = values
        .unwrap_or_else(|| vec![s])
        .into_iter()
        .map(mk_scon_persist)
        .collect();
    fill_array(out, &values, simple_alloc_1d_string_array);
}

fn read_var_info(v: &XmlVar, info: &mut VAR_INFO) {
    let x = &v.var;
    info.name = strdup(&x.name);
    info.inputIndex = x.input_index as c_int;
    info.id = x.value_reference as c_int;
    info.comment = strdup(&x.description);
    info.info.filename = strdup(&x.file_name);
    info.info.lineStart = x.start_line as c_int;
    info.info.colStart = x.start_column as c_int;
    info.info.lineEnd = x.end_line as c_int;
    info.info.colEnd = x.end_column as c_int;
    info.info.readonly = !x.has(init::FILE_WRITABLE) as c_int;
}

fn read_dimension(v: &XmlVar, dim: &mut DIMENSION_INFO) {
    let n = v.var.dimensions.len();
    dim.numberOfDimensions = n;
    if n == 0 {
        dim.dimensions = core::ptr::null_mut();
        dim.scalar_length = 1;
        return;
    }
    let arr: *mut DIMENSION_ATTRIBUTE = calloc(n);
    for (i, dimension) in v.var.dimensions.iter().enumerate() {
        let (start, vref) = match *dimension {
            init::Dimension::Size(n) => (n as c_int, -1),
            init::Dimension::ValueReference(r) => (-1, r as c_int),
        };
        let d = unsafe { &mut *arr.add(i) };
        d.start = start;
        d.valueReference = vref;
        d.ty = if start > 0 && vref == -1 { 0 } else { 1 };
    }
    dim.dimensions = arr;
    // Set once the structural parameters are known (`calculateAllScalarLength`).
    dim.scalar_length = usize::MAX;
}

/// C's `shouldFilterOutput`, over the flags this runtime has already parsed.
fn should_filter(v: &XmlVar) -> c_int {
    let ep = unsafe { crate::support::omc_flag[FLAG_EMIT_PROTECTED] } != 0;
    let ihr = unsafe { crate::support::omc_flag[FLAG_IGNORE_HIDERESULT] } != 0;
    let protected = v.get("isProtected") == "true" && v.get("hideResult") != "false";
    let hide = v.get("hideResult") == "true";
    let encrypted = v.get("isEncrypted") == "true";
    let mut filter = protected || hide;
    if !encrypted && ep && protected {
        filter = false;
    }
    if ihr && hide {
        filter = false;
    }
    filter as c_int
}

macro_rules! read_group {
    ($ty:ty, $out:expr, $vars:expr, $start:expr, $count:expr, $alias_map:expr, $attr:expr) => {{
        for i in 0..$count {
            let Some(v) = $vars.get(i).and_then(|o| o.as_ref()) else {
                continue;
            };
            let slot: &mut $ty = unsafe { &mut *$out.add($start + i) };
            read_var_info(v, &mut slot.info);
            read_dimension(v, &mut slot.dimension);
            slot.filterOutput = should_filter(v);
            slot.time_unvarying = 0;
            slot.startFromEquation = (&v.get("startFromEquation") == "true") as c_int;
            $attr(v, slot);
            $alias_map.insert(v.get("name").to_string(), ($start + i) as i64);
        }
    }};
}

/// The variable and parameter arrays `read_input` fills, plus the name ->
/// index maps the alias variables resolve through.
pub struct AliasMaps {
    pub vars: HashMap<String, i64>,
    pub params: HashMap<String, i64>,
}

/// C's `simple_alloc_1d_<type>_array`.
pub(crate) type AllocArray = unsafe extern "C" fn(*mut base_array_t, c_int);

unsafe extern "C" {
    pub(crate) fn simple_alloc_1d_real_array(dest: *mut base_array_t, n: c_int);
    pub(crate) fn simple_alloc_1d_integer_array(dest: *mut base_array_t, n: c_int);
    pub(crate) fn simple_alloc_1d_boolean_array(dest: *mut base_array_t, n: c_int);
    pub(crate) fn simple_alloc_1d_string_array(dest: *mut base_array_t, n: c_int);
    /// Resize a start attribute to `n` elements, repeating its values.
    pub(crate) fn real_array_ensure_size(a: *mut base_array_t, n: c_int);
    pub(crate) fn integer_array_ensure_size(a: *mut base_array_t, n: c_int);
    pub(crate) fn boolean_array_ensure_size(a: *mut base_array_t, n: c_int);
    /// `util/varinfo.h`: `positiveNominal` to its magnitude, the sign to `nominalSign`.
    fn normalizeNominal(attribute: *mut REAL_ATTRIBUTE, name: *const c_char);
}

unsafe extern "C" {
    /// `util/omc_string.h`. Immortal, so the attribute slots this fills can be
    /// released by the runtime like any other without freeing anything.
    fn omc_string_new_persist(str: *const c_char) -> *mut c_void;
    fn omc_string_new(str: *const c_char) -> *mut c_void;
    fn omc_string_slots_store(dst: *mut *mut c_void, src: *const *mut c_void, n: usize);
    fn omc_string_slots_release(slots: *mut *mut c_void, n: usize);
}

/// C's `omc_string_store`: the slot takes its own reference and drops the old one.
pub(crate) unsafe fn string_store(slot: *mut modelica_string, s: modelica_string) {
    unsafe { omc_string_slots_store(slot, &s, 1) };
}

/// [`string_store`] for `n` slots at once.
pub(crate) unsafe fn string_slots_store(dst: *mut modelica_string, src: *const modelica_string, n: usize) {
    if n > 0 && !dst.is_null() && !src.is_null() {
        unsafe { omc_string_slots_store(dst, src, n) };
    }
}

#[cfg(feature = "fmi")]
pub(crate) unsafe fn string_slots_release(slots: *mut modelica_string, n: usize) {
    if n > 0 && !slots.is_null() {
        unsafe { omc_string_slots_release(slots, n) };
    }
}

/// C's `omc_string_move` of a fresh `omc_string_new`: the slot owns the only
/// reference.
pub(crate) unsafe fn string_set_new(slot: *mut modelica_string, s: &[u8]) {
    let bytes = &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())];
    let c = std::ffi::CString::new(bytes).expect("no interior NUL left");
    let new = unsafe { omc_string_new(c.as_ptr()) };
    let old = unsafe { core::ptr::replace(slot, new) };
    unsafe { omc_string_slots_release(&mut { old }, 1) };
}

/// The byte offset of an `omc_string`'s data: it points at `struct omc_string_s`,
/// whose `mmc_uint_t len` comes before the bytes (`util/omc_string.h`).
const OMC_STRING_DATA: usize = core::mem::size_of::<usize>();

/// A `const char*` the generated code owns, as a `String`.
pub fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// The inverse of [`mk_scon_persist`]: the bytes of an `omc_string`.
pub fn string_value(p: *mut c_void) -> String {
    if p.is_null() {
        return String::new();
    }
    let data = unsafe { (p as *mut u8).add(OMC_STRING_DATA) };
    unsafe { core::ffi::CStr::from_ptr(data as *const c_char) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(feature = "fmi")]
/// [`string_value`] without the UTF-8 round trip.
pub fn string_bytes<'a>(p: *mut c_void) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    unsafe { core::ffi::CStr::from_ptr((p as *mut u8).add(OMC_STRING_DATA) as *const c_char) }.to_bytes()
}

pub fn mk_scon_persist(s: &str) -> *mut c_void {
    // A NUL would end the string for every C reader of it anyway.
    let bytes = &s.as_bytes()[..s.as_bytes().iter().position(|&b| b == 0).unwrap_or(s.len())];
    let c = std::ffi::CString::new(bytes).expect("no interior NUL left");
    unsafe { omc_string_new_persist(c.as_ptr()) }
}

use openmodelica_sim_meta::omclog;

fn check_changeable(v: &XmlVar) -> bool {
    let changeable = v.get("isValueChangeable") == "true";
    if !changeable {
        omclog::warning!(
            omclog::STDOUT,
            false,
            "It is not possible to override the following quantity: {}\nIt seems to be structural, final, protected or evaluated or has a non-constant binding.",
            v.var.name
        );
    }
    changeable
}

/// Move the overrides of alias variables to the variables they refer to: an
/// alias variable has no start value of its own.
fn move_alias_overrides(
    xml: &InitXml,
    map: &mut Vec<(String, String)>,
    index: &mut HashMap<String, usize>,
    used: &mut Vec<bool>,
) -> Result<(), String> {
    for v in ["rAli", "iAli", "bAli", "sAli"]
        .iter()
        .flat_map(|g| xml.group(g))
        .flatten()
    {
        let name = &v.var.name;
        let Some(&k) = index.get(&**name) else { continue };
        used[k] = true;
        if !check_changeable(v) {
            continue;
        }
        let given = map[k].1.clone();
        omclog::info!(omclog::SOLVER, false, "override {name} = {given}");
        let mut value = override_number(v, &xml.enumerations, given.clone())?;
        if v.get("alias") == "negatedAlias" {
            value =
                negated_start(v, &value).ok_or_else(|| format!("Invalid value in override flag: {name}={given}"))?;
        }
        let target = v.get("aliasVariable").into_owned();
        match index.get(&target) {
            Some(&t) => {
                let old = &map[t].1;
                omclog::warning!(
                    omclog::STDOUT,
                    false,
                    "You are overriding variable: {target}={old} again with {name}={given}.",
                );
                map[t].1 = value;
            }
            None => {
                index.insert(target.clone(), map.len());
                map.push((target, value));
                used.push(false);
            }
        }
    }
    Ok(())
}

/// The start value of the target of a negated alias.
fn negated_start(v: &XmlVar, value: &str) -> Option<String> {
    if v.var.base_type == init::BOOLEAN {
        return Some(if matches!(value, "true" | "1") { "false" } else { "true" }.to_string());
    }
    value.parse::<f64>().ok().map(|x| (-x).to_string())
}

/// C's `doOverride`: `-override` / `-overrideFile` rewrite the `start` attribute
/// of every quantity the XML marks `isValueChangeable`, before anything reads it.
/// The walk is in C's order, so the log lines and warnings come out in it too.
pub fn do_override(xml: &mut InitXml, flags: &openmodelica_sim_meta::simflags::SimFlags) -> Result<(), String> {
    let raw = flags.override_raw.as_deref();
    let file = flags.override_file.as_ref();
    if let (Some(raw), Some((path, _))) = (raw, file) {
        omclog::info!(omclog::SOLVER, false, "using -override={raw} and -overrideFile={path}");
    }
    if let Some((path, _)) = file {
        omclog::info!(omclog::SOLVER, false, "read override values from file: {path}");
    }
    if raw.is_none() && file.is_none() {
        omclog::info(omclog::SOLVER, false, "NO override given on the command line.");
        return Ok(());
    }
    fn given(v: Option<&str>) -> &str {
        v.unwrap_or("[not given]")
    }
    omclog::info!(omclog::SOLVER, false, "-override={}", given(raw));
    omclog::info!(
        omclog::SOLVER,
        false,
        "-overrideFile={}",
        given(file.map(|(_, j)| j.as_str()))
    );

    // C fills a hash map, so a repeated name keeps the last value and warns; the
    // insertion order is the one the unused-override warnings come out in.
    let mut map: Vec<(String, String)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (name, val) in &flags.overrides {
        match index.get(name) {
            Some(&k) => {
                let old = &map[k].1;
                omclog::warning!(
                    omclog::STDOUT,
                    false,
                    "You are overriding variable: {name}={old} again with {name}={val}.",
                );
                map[k].1 = val.clone();
            }
            None => {
                index.insert(name.clone(), map.len());
                map.push((name.clone(), val.clone()));
            }
        }
    }
    let mut used: Vec<bool> = vec![false; map.len()];
    move_alias_overrides(xml, &mut map, &mut index, &mut used)?;

    // C walks `rSta`/`rDer` together by index, then the rest group by group; only
    // the two real-parameter groups warn about a value near zero.
    let n_states = read_long(xml.md("numberOfContinuousStates"), 0) as usize;
    let n_real_alg = read_long(xml.md("numberOfRealAlgebraicVariables"), 0) as usize;
    let plan: &[(&str, usize, bool)] = &[
        ("rSta", n_states, false),
        ("rDer", n_states, false),
        ("rAlg", n_real_alg, false),
        (
            "iAlg",
            read_long(xml.md("numberOfIntegerAlgebraicVariables"), 0) as usize,
            false,
        ),
        (
            "bAlg",
            read_long(xml.md("numberOfBooleanAlgebraicVariables"), 0) as usize,
            false,
        ),
        (
            "sAlg",
            read_long(xml.md("numberOfStringAlgebraicVariables"), 0) as usize,
            false,
        ),
        ("rPar", read_long(xml.md("numberOfRealParameters"), 0) as usize, true),
        ("iPar", read_long(xml.md("numberOfIntegerParameters"), 0) as usize, true),
        (
            "bPar",
            read_long(xml.md("numberOfBooleanParameters"), 0) as usize,
            false,
        ),
        ("sPar", read_long(xml.md("numberOfStringParameters"), 0) as usize, false),
    ];
    // C interleaves the two state groups; the rest follow in order.
    let order: Vec<(&str, usize, bool)> = {
        let mut v = Vec::new();
        for i in 0..n_states {
            v.push(("rSta", i, false));
            v.push(("rDer", i, false));
        }
        for &(g, n, warn) in &plan[2..] {
            for i in 0..n {
                v.push((g, i, warn));
            }
        }
        v
    };
    for (group, i, warn_small) in order {
        let k = init::CLASS_TYPES.iter().position(|c| *c == group);
        let Some(slot) = k.and_then(|k| xml.groups[k].get_mut(i)) else {
            continue;
        };
        let Some(v) = slot.as_mut() else { continue };
        let name = v.get("name").to_string();
        let Some(&k) = index.get(&name) else { continue };
        used[k] = true;
        let mut value = map[k].1.clone();
        if !check_changeable(v) {
            continue;
        }
        omclog::info!(omclog::SOLVER, false, "override {name} = {value}");
        value = override_number(v, &xml.enumerations, value)?;
        if warn_small && value.parse::<f64>().map(|x| x.abs() < 1e-6).unwrap_or(false) {
            omclog::warning!(
                omclog::STDOUT,
                false,
                "You are overriding {name} with a small value or zero.\nThis could lead to numerically dirty solutions or divisions by zero if not tearingStrictness=veryStrict.",
            );
        }
        v.set_start(value);
    }
    for (k, (name, _)) in map.iter().enumerate() {
        if !used[k] {
            omclog::warning!(
                omclog::STDOUT,
                false,
                "simulation_input.c: override variable name not found in model: {name}\n",
            );
        }
    }
    omclog::info(omclog::SOLVER, false, "override done!");
    Ok(())
}

/// The number of an `-override` value: the value itself, or the position of an
/// enumeration literal, with or without the name of its type.
fn override_number(v: &XmlVar, enumerations: &HashMap<String, Vec<String>>, value: String) -> Result<String, String> {
    let base = v.var.base_type;
    if v.var.has(init::ARRAY) || !matches!(base, init::REAL | init::INTEGER | init::ENUMERATION) {
        return Ok(value);
    }
    if base == init::ENUMERATION
        && let Some(literals) = enumerations.get(&v.var.declared_type)
        && let Some(k) = literals.iter().position(|l| {
            value
                .strip_suffix(l.as_str())
                .is_some_and(|q| q.is_empty() || q.ends_with('.'))
        })
    {
        return Ok((k + 1).to_string());
    }
    if value.parse::<f64>().is_ok() || value == "true" || value == "false" {
        return Ok(value);
    }
    Err(format!("Invalid value in override flag: {}={value}", v.var.name))
}

/// `readModelSizes`: the numbers of variables, events, systems, ... of the
/// model.
pub fn read_sizes(xml: &InitXml, md: &mut MODEL_DATA) {
    let n = |key: &str| read_long(xml.md(key), 0) as c_long;
    md.nStatesArray = n("numberOfContinuousStates");
    md.nVariablesRealArray = 2 * md.nStatesArray + n("numberOfRealAlgebraicVariables");
    md.nAliasRealArray = n("numberOfRealAliases");
    md.nParametersRealArray = n("numberOfRealParameters");

    md.nParametersIntegerArray = n("numberOfIntegerParameters");
    md.nVariablesIntegerArray = n("numberOfIntegerAlgebraicVariables");
    md.nAliasIntegerArray = n("numberOfIntegerAliases");

    md.nParametersBooleanArray = n("numberOfBooleanParameters");
    md.nVariablesBooleanArray = n("numberOfBooleanAlgebraicVariables");
    md.nAliasBooleanArray = n("numberOfBooleanAliases");

    md.nParametersStringArray = n("numberOfStringParameters");
    md.nVariablesStringArray = n("numberOfStringAlgebraicVariables");
    md.nAliasStringArray = n("numberOfStringAliases");

    md.nParametersReal = md.nParametersRealArray;
    md.nParametersInteger = md.nParametersIntegerArray;
    md.nParametersBoolean = md.nParametersBooleanArray;
    md.nParametersString = md.nParametersStringArray;
    md.nDiscreteRealArray = n("numberOfDiscreteReals");
    md.nInputVars = n("numberOfInputVariables");
    md.nOutputVars = n("numberOfOutputVariables");
    md.nZeroCrossings = n("numberOfEventIndicators");
    md.nSamples = n("numberOfTimeEvents");
    md.nRelations = n("numberOfRelations");
    md.nMathEvents = n("numberOfMathEvents");
    md.nExtObjs = n("numberOfExternalObjects");
    md.modelDataXml.nFunctions = n("numberOfFunctions");
    md.modelDataXml.nEquations = n("numberOfEquations");
    md.nMixedSystems = n("numberOfMixedSystems");
    md.nLinearSystems = n("numberOfLinearSystems");
    md.nNonLinearSystems = n("numberOfNonLinearSystems");
    md.nStateSets = n("numberOfStateSets");
    md.nJacobians = n("numberOfJacobians");
    md.nOptimizeConstraints = n("numberOfOptimizeConstraints");
    md.nOptimizeFinalConstraints = n("numberOfOptimizeFinalConstraints");
    md.nDelayExpressions = n("numberOfDelayExpressions");
    md.nBaseClocks = n("numberOfBaseClocks");
    md.nSpatialDistributions = n("numberOfSpatialDistributions");
    md.nSensitivityVars = n("numberOfSensitivityVariables");
    md.nSensitivityParamVars = n("numberOfSensitivityParameters");
    md.nSetcVars = n("numberOfSetcVariables");
    md.ndataReconVars = n("numberOfDataReconciliationVariables");
    md.nSetbVars = n("numberOfSetbVariables");
    md.nRelatedBoundaryConditions = n("numberOfRelatedBoundaryConditions");
}

/// `read_experiment`: the `<DefaultExperiment>` settings, which the command line
/// may override later.
pub fn read_experiment(xml: &InitXml, si: &mut SIMULATION_INFO) {
    si.startTime = read_real(xml.experiment("startTime"), 0.0);
    si.stopTime = read_real(xml.experiment("stopTime"), 1.0);
    si.stepSize = read_real(xml.experiment("stepSize"), (si.stopTime - si.startTime) / 500.0);
    si.tolerance = read_real(xml.experiment("tolerance"), 1e-5);
    si.solverMethod = strdup(xml.experiment("solver"));
    si.outputFormat = strdup(xml.experiment("outputFormat"));
    si.variableFilter = strdup(xml.experiment("variableFilter"));
    si.numSteps = if si.stepSize > 0.0 {
        ((si.stopTime - si.startTime) / si.stepSize).round() as modelica_integer
    } else {
        0
    };
}

/// `allocModelDataVars` + the `read_variables` calls: every variable and
/// parameter array of `modelData`, in the order the C reader fills them.
pub fn read_variables(xml: &InitXml, md: &mut MODEL_DATA) -> AliasMaps {
    let mut maps = AliasMaps {
        vars: HashMap::new(),
        params: HashMap::new(),
    };

    md.realVarsData = calloc(md.nVariablesRealArray as usize);
    md.integerVarsData = calloc(md.nVariablesIntegerArray as usize);
    md.booleanVarsData = calloc(md.nVariablesBooleanArray as usize);
    md.stringVarsData = calloc(md.nVariablesStringArray as usize);
    md.realParameterData = calloc(md.nParametersRealArray as usize);
    md.integerParameterData = calloc(md.nParametersIntegerArray as usize);
    md.booleanParameterData = calloc(md.nParametersBooleanArray as usize);
    md.stringParameterData = calloc(md.nParametersStringArray as usize);
    md.realAlias = calloc(md.nAliasRealArray as usize);
    md.integerAlias = calloc(md.nAliasIntegerArray as usize);
    md.booleanAlias = calloc(md.nAliasBooleanArray as usize);
    md.stringAlias = calloc(md.nAliasStringArray as usize);
    md.realSensitivityData = calloc(md.nSensitivityVars.max(0) as usize);

    let real_attr = |v: &XmlVar, slot: &mut STATIC_REAL_DATA| {
        read_array_real(&mut slot.attribute.start, v, "start", 0.0);
        slot.attribute.fixed = read_bool(&v.get("fixed"));
        slot.attribute.useNominal = read_bool(&v.get("useNominal"));
        read_array_real(&mut slot.attribute.positiveNominal, v, "nominal", 1.0);
        unsafe { normalizeNominal(&mut slot.attribute, slot.info.name) };
        read_array_real(&mut slot.attribute.min, v, "min", REAL_MIN);
        read_array_real(&mut slot.attribute.max, v, "max", REAL_MAX);
        slot.attribute.unit = mk_scon_persist(&v.get("unit"));
        slot.attribute.displayUnit = mk_scon_persist(&v.get("displayUnit"));
    };
    let int_attr = |v: &XmlVar, slot: &mut STATIC_INTEGER_DATA| {
        read_array_integer(&mut slot.attribute.start, v, "start", 0);
        slot.attribute.fixed = read_bool(&v.get("fixed"));
        read_array_integer(&mut slot.attribute.min, v, "min", INTEGER_MIN);
        read_array_integer(&mut slot.attribute.max, v, "max", INTEGER_MAX);
    };
    let bool_attr = |v: &XmlVar, slot: &mut STATIC_BOOLEAN_DATA| {
        read_array_boolean(&mut slot.attribute.start, v);
        slot.attribute.fixed = read_bool(&v.get("fixed"));
    };
    let str_attr = |v: &XmlVar, slot: &mut STATIC_STRING_DATA| {
        let is_scalar = slot.dimension.numberOfDimensions == 0;
        read_array_string(&mut slot.attribute.start, &v.get("start"), is_scalar);
    };

    let n_states = md.nStatesArray as usize;
    let n_real = md.nVariablesRealArray as usize;
    read_group!(
        STATIC_REAL_DATA,
        md.realVarsData,
        xml.group("rSta"),
        0,
        n_states,
        maps.vars,
        real_attr
    );
    read_group!(
        STATIC_REAL_DATA,
        md.realVarsData,
        xml.group("rDer"),
        n_states,
        n_states,
        maps.vars,
        real_attr
    );
    read_group!(
        STATIC_REAL_DATA,
        md.realVarsData,
        xml.group("rAlg"),
        2 * n_states,
        n_real - 2 * n_states,
        maps.vars,
        real_attr
    );
    // `-idaSensitivity`'s parameters and `$Sensitivities.<par>.<state>` results.
    let mut sens_names = HashMap::new();
    read_group!(
        STATIC_REAL_DATA,
        md.realSensitivityData,
        xml.group("rSen"),
        0,
        md.nSensitivityVars.max(0) as usize,
        sens_names,
        real_attr
    );
    read_group!(
        STATIC_INTEGER_DATA,
        md.integerVarsData,
        xml.group("iAlg"),
        0,
        md.nVariablesIntegerArray as usize,
        maps.vars,
        int_attr
    );
    read_group!(
        STATIC_BOOLEAN_DATA,
        md.booleanVarsData,
        xml.group("bAlg"),
        0,
        md.nVariablesBooleanArray as usize,
        maps.vars,
        bool_attr
    );
    read_group!(
        STATIC_STRING_DATA,
        md.stringVarsData,
        xml.group("sAlg"),
        0,
        md.nVariablesStringArray as usize,
        maps.vars,
        str_attr
    );

    read_group!(
        STATIC_REAL_DATA,
        md.realParameterData,
        xml.group("rPar"),
        0,
        md.nParametersRealArray as usize,
        maps.params,
        real_attr
    );
    read_group!(
        STATIC_INTEGER_DATA,
        md.integerParameterData,
        xml.group("iPar"),
        0,
        md.nParametersIntegerArray as usize,
        maps.params,
        int_attr
    );
    read_group!(
        STATIC_BOOLEAN_DATA,
        md.booleanParameterData,
        xml.group("bPar"),
        0,
        md.nParametersBooleanArray as usize,
        maps.params,
        bool_attr
    );
    read_group!(
        STATIC_STRING_DATA,
        md.stringParameterData,
        xml.group("sPar"),
        0,
        md.nParametersStringArray as usize,
        maps.params,
        str_attr
    );

    read_alias(md.realAlias, xml.group("rAli"), md.nAliasRealArray as usize, &maps);
    read_alias(
        md.integerAlias,
        xml.group("iAli"),
        md.nAliasIntegerArray as usize,
        &maps,
    );
    read_alias(
        md.booleanAlias,
        xml.group("bAli"),
        md.nAliasBooleanArray as usize,
        &maps,
    );
    read_alias(md.stringAlias, xml.group("sAli"), md.nAliasStringArray as usize, &maps);

    maps
}

/// `read_alias_var`: resolve each alias to the variable or parameter it reads,
/// keeping C's `negate` / `aliasType` encoding.
fn read_alias(out: *mut DATA_ALIAS, vars: &[Option<XmlVar>], count: usize, maps: &AliasMaps) {
    for i in 0..count {
        let Some(v) = vars.get(i).and_then(|o| o.as_ref()) else {
            continue;
        };
        let slot = unsafe { &mut *out.add(i) };
        read_var_info(v, &mut slot.info);
        slot.filterOutput = should_filter(v);
        slot.unit = mk_scon_persist(&v.get("unit"));
        slot.displayUnit = mk_scon_persist(&v.get("displayUnit"));
        let alias = v.get("alias");
        slot.negate = (alias == "negatedAlias") as c_int;
        let target = v.get("aliasVariable");
        if target == "time" {
            slot.aliasType = 2;
            slot.nameID = 0;
        } else if let Some(ix) = maps.vars.get(&*target) {
            slot.aliasType = 0;
            slot.nameID = *ix as c_int;
        } else if let Some(ix) = maps.params.get(&*target) {
            slot.aliasType = 1;
            slot.nameID = *ix as c_int;
        } else {
            // C leaves an unresolved alias pointing at index 0 of the variables.
            slot.aliasType = 0;
            slot.nameID = 0;
        }
    }
}

/// C's `initializeOutputFilter` (`simulation_runtime.c`): `variableFilter` as a
/// POSIX extended regex over every result name, on top of the protected/hidden
/// verdicts `read_variables` left. An alias that matches keeps the variable it
/// names; a parameter alias only where the format writes parameters cheaply
/// (`mat`).
#[cfg(feature = "standalone")]
pub fn initialize_output_filter(md: &mut MODEL_DATA, filter: &str, cheap_aliases_and_params: bool) {
    let pattern = format!("^({filter})$");
    if pattern == "^(.*)$" {
        return;
    }
    let re = match openmodelica_regex::Regex::new(&pattern) {
        Ok(re) => re,
        Err(err) => {
            eprintln!(
                "Failed to compile regular expression: {pattern} with error: {err}. Defaulting to outputting all variables."
            );
            return;
        }
    };
    // A name the model description could not decode is one no pattern matches.
    let dropped = |name: *const c_char| -> modelica_boolean {
        let name = unsafe { core::ffi::CStr::from_ptr(name) };
        !name.to_str().is_ok_and(|n| re.is_match(n)) as modelica_boolean
    };
    macro_rules! filter_group {
        ($n:expr, $vars:expr, $n_alias:expr, $aliases:expr, $params:expr) => {{
            for i in 0..$n as usize {
                let v = unsafe { &mut *$vars.add(i) };
                if v.filterOutput == 0 {
                    v.filterOutput = dropped(v.info.name);
                }
            }
            for i in 0..$n_alias as usize {
                let al = unsafe { &mut *$aliases.add(i) };
                if al.filterOutput != 0 {
                    continue;
                }
                match al.aliasType {
                    0 => {
                        al.filterOutput = dropped(al.info.name);
                        if al.filterOutput == 0 {
                            unsafe { (*$vars.add(al.nameID as usize)).filterOutput = 0 };
                        }
                    }
                    1 => {
                        al.filterOutput = dropped(al.info.name);
                        if al.filterOutput == 0 && cheap_aliases_and_params {
                            unsafe { (*$params.add(al.nameID as usize)).filterOutput = 0 };
                        }
                    }
                    _ => {}
                }
            }
        }};
    }
    filter_group!(
        md.nVariablesRealArray,
        md.realVarsData,
        md.nAliasRealArray,
        md.realAlias,
        md.realParameterData
    );
    filter_group!(
        md.nVariablesIntegerArray,
        md.integerVarsData,
        md.nAliasIntegerArray,
        md.integerAlias,
        md.integerParameterData
    );
    filter_group!(
        md.nVariablesBooleanArray,
        md.booleanVarsData,
        md.nAliasBooleanArray,
        md.booleanAlias,
        md.booleanParameterData
    );
    filter_group!(
        md.nVariablesStringArray,
        md.stringVarsData,
        md.nAliasStringArray,
        md.stringAlias,
        md.stringParameterData
    );
}
