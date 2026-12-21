//! Reads `<prefix>_init.bin`, the variables and default experiment of a model
//! that omc writes (`Compiler/SimCode/SerializeInitBin.mo`). The format is
//! described in `SimulationRuntime/c/util/omc_init_bin.h`, the C runtime's
//! reader, which C FMUs build from C sources.

use std::fmt::Write;

pub const VERSION: u32 = 4;
const STRINGS: usize = 1;
const MODEL: usize = 2;
const EXPERIMENT: usize = 3;
const ENUMERATIONS: usize = 4;
const LITERALS: usize = 5;
const KINDS: usize = 6;
const NAMES: usize = 7;
const FILES: usize = 8;
const POSITIONS: usize = 9;
const POSITION_TABLE: usize = 10;
const REALS: usize = 11;
const INTEGERS: usize = 12;
const TEXTS: usize = 13;
const TEXT_TABLE: usize = 14;
const ALIASES: usize = 15;
const INPUTS: usize = 16;
const JACOBIANS: usize = 17;
const INDICES: usize = 18;
const NONLINEAR_SYSTEMS: usize = 19;
const LINEAR_SYSTEMS: usize = 20;
const ZERO_CROSSINGS: usize = 21;
const RELATIONS: usize = 22;
const EQUATIONS: usize = 23;
const EQUATION_REFS: usize = 24;
const FUNCTIONS: usize = 25;
const NUM_SECTION_IDS: usize = 26;

pub const CLASS_TYPES: [&str; 15] = [
    "rSta", "rDer", "rAlg", "rPar", "rAli", "iAlg", "iPar", "iAli", "bAlg", "bPar", "bAli", "sAlg", "sPar", "sAli",
    "rSen",
];
pub const BASE_TYPES: [&str; 6] = ["Real", "Integer", "Boolean", "String", "Enumeration", "ExternalObject"];
pub const VARIABILITY: [&str; 4] = ["continuous", "discrete", "parameter", "constant"];
pub const CAUSALITY: [&str; 6] = ["local", "none", "output", "input", "parameter", "calculatedParameter"];

pub const REAL: u8 = 0;
pub const INTEGER: u8 = 1;
pub const BOOLEAN: u8 = 2;
pub const STRING: u8 = 3;
pub const ENUMERATION: u8 = 4;
pub const EXTERNAL_OBJECT: u8 = 5;

const REAL_SENSITIVITY: u8 = 14;

/// The section of an [`Equation`], as `_info.json` names them.
pub const EQ_SECTION_INITIAL: u8 = 1;
pub const EQ_SECTION_INITIAL_LAMBDA0: u8 = 2;
pub const EQ_SECTION_REGULAR: u8 = 4;
/// The tags of an [`Equation`] that is a system of equations.
pub const EQ_TAG_SYSTEM: u8 = 5;
pub const EQ_TAG_TORN_SYSTEM: u8 = 6;
pub const NO_ALIAS: u8 = 0;
pub const ALIAS: u8 = 1;
pub const NEGATED_ALIAS: u8 = 2;

pub const DISCRETE: u16 = 1;
pub const VALUE_CHANGEABLE: u16 = 2;
pub const PROTECTED: u16 = 4;
pub const ENCRYPTED: u16 = 8;
pub const INIT_NONLINEAR: u16 = 16;
pub const FIXED: u16 = 32;
pub const RELATIVE_QUANTITY: u16 = 64;
pub const FILE_WRITABLE: u16 = 128;
pub const ARRAY: u16 = 256;
pub const USE_NOMINAL: u16 = 512;
pub const START_FROM_EQUATION: u16 = 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Real(f64),
    Integer(i64),
    Boolean(bool),
    String(String),
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub name: String,
    pub identifier: String,
    pub description: String,
    pub guid: String,
    pub generation_tool: String,
    pub generation_date_and_time: String,
    pub omhome: String,
    /// In the order of `COUNT_NAMES`.
    pub counts: [i32; 19],
    /// In the order of `SIZE_NAMES`.
    pub sizes: [i32; 24],
}

pub const COUNT_NAMES: [&str; 19] = [
    "numberOfContinuousStates",
    "numberOfRealAlgebraicVariables",
    "numberOfRealAlgebraicAliasVariables",
    "numberOfRealParameters",
    "numberOfIntegerAlgebraicVariables",
    "numberOfIntegerAliasVariables",
    "numberOfIntegerParameters",
    "numberOfBooleanAlgebraicVariables",
    "numberOfBooleanAliasVariables",
    "numberOfBooleanParameters",
    "numberOfStringAlgebraicVariables",
    "numberOfStringAliasVariables",
    "numberOfStringParameters",
    "numberOfEventIndicators",
    "numberOfTimeEvents",
    "numberOfInputVariables",
    "numberOfOutputVariables",
    "numberOfExternalObjects",
    "numberOfFunctions",
];

/// The other numbers of the model, which [`InitFile::to_text`] leaves out.
pub const SIZE_NAMES: [&str; 24] = [
    "numberOfRealAliases",
    "numberOfIntegerAliases",
    "numberOfBooleanAliases",
    "numberOfStringAliases",
    "numberOfDiscreteReals",
    "numberOfRelations",
    "numberOfMathEvents",
    "numberOfEquations",
    "numberOfMixedSystems",
    "numberOfLinearSystems",
    "numberOfNonLinearSystems",
    "numberOfStateSets",
    "numberOfJacobians",
    "numberOfOptimizeConstraints",
    "numberOfOptimizeFinalConstraints",
    "numberOfDelayExpressions",
    "numberOfBaseClocks",
    "numberOfSpatialDistributions",
    "numberOfSensitivityVariables",
    "numberOfSensitivityParameters",
    "numberOfSetcVariables",
    "numberOfDataReconciliationVariables",
    "numberOfSetbVariables",
    "numberOfRelatedBoundaryConditions",
];

#[derive(Clone, Debug, Default)]
pub struct Experiment {
    pub start_time: f64,
    pub stop_time: f64,
    pub step_size: f64,
    pub tolerance: f64,
    pub solver: String,
    pub output_format: String,
    pub variable_filter: String,
}

#[derive(Clone, Debug, Default)]
pub struct Enumeration {
    pub name: String,
    /// The literals, with the values 1, 2, ...
    pub literals: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Variable {
    pub name: String,
    pub description: String,
    pub file_name: String,
    pub unit: String,
    pub display_unit: String,
    /// The enumeration type or external object class, else empty.
    pub declared_type: String,
    /// The variable this one is an alias of, else empty.
    pub alias_variable: String,
    pub value_reference: i32,
    pub input_index: i32,
    pub class_index: i32,
    pub start_line: i32,
    pub start_column: i32,
    pub end_line: i32,
    pub end_column: i32,
    pub class_type: u8,
    pub base_type: u8,
    pub variability: u8,
    pub causality: u8,
    pub alias: u8,
    /// 0 not given, 1 false, 2 true.
    pub hide_result: u8,
    pub flags: u16,
    /// Per dimension its size, or the value reference of the Integer parameter that gives it.
    pub dimensions: Vec<Dimension>,
    /// Empty if not given. One value for an array is the value of all elements.
    pub start: Vec<Value>,
    pub min: Vec<Value>,
    pub max: Vec<Value>,
    pub nominal: Vec<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    Size(i64),
    ValueReference(i64),
}

impl Variable {
    pub fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// The sparsity pattern, coloring and nonlinear pattern that omc computed for
/// a Jacobian.
#[derive(Clone, Debug, Default)]
pub struct Jacobian {
    pub name: String,
    /// The start of each column in `index`, one more than the columns.
    pub leadindex: Vec<u32>,
    /// The row indices.
    pub index: Vec<u32>,
    /// The color of each column, from 1.
    pub color_cols: Vec<u32>,
    pub num_colors: u32,
    pub nonlinear: Option<NonlinearPattern>,
}

/// C's `NONLINEAR_PATTERN`.
#[derive(Clone, Debug, Default)]
pub struct NonlinearPattern {
    pub index_var: Vec<u32>,
    pub index_eqn: Vec<u32>,
    pub columns: Vec<u32>,
    pub rows: Vec<u32>,
}

impl NonlinearPattern {
    /// The pattern from its starts by variable and equation indices, with the
    /// transpose by equation, or None if they do not form a pattern of `eqns`
    /// equations.
    pub fn by_variable(index_var: Vec<u32>, columns: Vec<u32>, eqns: usize) -> Option<NonlinearPattern> {
        let nnz = columns.len();
        let valid = index_var.first() == Some(&0)
            && index_var.windows(2).all(|w| w[0] <= w[1])
            && index_var.last() == Some(&(nnz as u32))
            && columns.iter().all(|&e| (e as usize) < eqns);
        if !valid {
            return None;
        }
        let mut index_eqn = vec![0u32; eqns + 1];
        for &e in &columns {
            index_eqn[e as usize + 1] += 1;
        }
        for e in 0..eqns {
            index_eqn[e + 1] += index_eqn[e];
        }
        let mut next = index_eqn.clone();
        let mut rows = vec![0u32; nnz];
        for (v, w) in index_var.windows(2).enumerate() {
            for &e in &columns[w[0] as usize..w[1] as usize] {
                rows[next[e as usize] as usize] = v as u32;
                next[e as usize] += 1;
            }
        }
        Some(NonlinearPattern {
            index_var,
            index_eqn,
            columns,
            rows,
        })
    }
}

/// A nonlinear system whose static data the runtime takes from the file.
#[derive(Clone, Debug, Default)]
pub struct NonlinearSystem {
    pub equation_index: u32,
    /// The index in `nonlinearSystemData`.
    pub position: u32,
    /// The Jacobian of the sparsity and nonlinear patterns, or "".
    pub jacobian: String,
    pub size: u32,
    /// 1 homotopy support, 2 mixed system, 4 `values` are there.
    pub flags: u32,
    pub jacobian_index: i32,
    pub matrix_format: u32,
    pub equations: Vec<u32>,
    /// A kind, an array index and an element per iteration variable, see
    /// omc_init_bin.h.
    pub values: Vec<i32>,
}

/// A linear system: its runs {position, array index, element, length, kind}.
#[derive(Clone, Debug, Default)]
pub struct LinearSystem {
    pub equation_index: u32,
    /// The index in `linearSystemData`.
    pub position: u32,
    pub size: u32,
    pub nnz: u32,
    pub matrix_format: u32,
    pub method: u32,
    pub jacobian_index: i32,
    pub runs: Vec<[i32; 5]>,
}

#[derive(Clone, Debug, Default)]
pub struct ZeroCrossing {
    pub description: String,
    /// The equations it occurs in.
    pub equations: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct InitFile {
    pub model: Model,
    pub experiment: Experiment,
    pub enumerations: Vec<Enumeration>,
    /// Ordered by class type, as the runtime arrays.
    pub variables: Vec<Variable>,
    pub jacobians: Vec<Jacobian>,
    pub nonlinear_systems: Vec<NonlinearSystem>,
    pub linear_systems: Vec<LinearSystem>,
    pub zero_crossings: Vec<ZeroCrossing>,
    pub relations: Vec<String>,
}

/// An equation of the model by its index: what `_info.json` gives the runtime.
#[derive(Clone, Debug, Default)]
pub struct Equation {
    pub section: u8,
    pub tag: u8,
    pub defines: Vec<String>,
    pub uses: Vec<String>,
}

/// The equations by index and the function names, which only messages, logs and
/// `+profiling` read, so [`InitFile::parse`] leaves them for [`equations`].
#[derive(Clone, Debug, Default)]
pub struct Equations {
    pub equations: Vec<Equation>,
    pub functions: Vec<String>,
}

#[derive(Clone, Copy, Default)]
struct Section<'a> {
    data: &'a [u8],
    width: usize,
}

impl Section<'_> {
    /// Element `k` of a column of unsigned integers of 2 or 4 bytes.
    fn index(&self, k: usize) -> Result<usize, String> {
        let o = k * self.width;
        match self.width {
            2 if o + 2 <= self.data.len() => Ok(u16_at(self.data, o) as usize),
            4 if o + 4 <= self.data.len() => Ok(u32_at(self.data, o) as usize),
            _ => Err(format!("index {k} out of range")),
        }
    }
}

fn sections(d: &[u8]) -> Result<[Section<'_>; NUM_SECTION_IDS], String> {
    if d.len() < 8 || &d[..4] != b"OMCI" {
        return Err("not an init.bin file".into());
    }
    let version = u16_at(d, 4) as u32;
    if version != VERSION {
        return Err(format!("unsupported version {version}, expected {VERSION}"));
    }
    let num_sections = u16_at(d, 6) as usize;
    if 8 + 12 * num_sections > d.len() {
        return Err("truncated section table".into());
    }
    let mut sec = [Section::default(); NUM_SECTION_IDS];
    for i in 0..num_sections {
        let e = 8 + 12 * i;
        let (id, width, offset, size) = (
            u16_at(d, e) as usize,
            u16_at(d, e + 2) as usize,
            u32_at(d, e + 4) as usize,
            u32_at(d, e + 8) as usize,
        );
        let data = d
            .get(offset..offset.checked_add(size).ok_or("section out of range")?)
            .ok_or_else(|| format!("section {id} out of range"))?;
        if id < NUM_SECTION_IDS {
            sec[id] = Section { data, width };
        }
    }
    Ok(sec)
}

/// The EQUATIONS, EQUATION_REFS and FUNCTIONS sections of an init.bin file. A
/// file without them has none.
pub fn equations(d: &[u8]) -> Result<Equations, String> {
    let sec = sections(d)?;
    let strings = sec[STRINGS].data;
    let n = sec[KINDS].data.len() / 4;
    let names: Vec<&[u8]> = sec[NAMES].data.split(|&b| b == 0).take(n).collect();
    let refs = sec[EQUATION_REFS].data;
    // Twice a variable's position in KINDS, or twice a string's offset plus one.
    let name = |r: u32| -> Result<String, String> {
        if r & 1 != 0 {
            return string(strings, r >> 1);
        }
        names
            .get((r >> 1) as usize)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .ok_or_else(|| format!("variable {r} out of range"))
    };
    let names_at = |start: usize, count: usize| -> Result<Vec<String>, String> {
        (start..start + count)
            .map(|k| {
                refs.get(4 * k..4 * k + 4)
                    .ok_or_else(|| "equation reference out of range".to_string())
                    .and_then(|b| name(u32_at(b, 0)))
            })
            .collect()
    };
    let mut equations: Vec<Equation> = Vec::new();
    for r in sec[EQUATIONS].data.chunks_exact(20) {
        let index = u32_at(r, 0) as usize;
        let kind = u32_at(r, 4);
        let (start, defines, uses) = (u32_at(r, 8) as usize, u32_at(r, 12) as usize, u32_at(r, 16) as usize);
        if index >= equations.len() {
            equations.resize(index + 1, Equation::default());
        }
        equations[index] = Equation {
            section: kind as u8,
            tag: (kind >> 8) as u8,
            defines: names_at(start, defines)?,
            uses: names_at(start + defines, uses)?,
        };
    }
    let functions = sec[FUNCTIONS]
        .data
        .chunks_exact(4)
        .map(|r| string(strings, u32_at(r, 0)))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Equations { equations, functions })
}

fn u16_at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
fn i32_at(d: &[u8], o: usize) -> i32 {
    u32_at(d, o) as i32
}
fn f64_at(d: &[u8], o: usize) -> f64 {
    f64::from_bits(u64::from_le_bytes(d[o..o + 8].try_into().unwrap()))
}

fn string(strings: &[u8], offset: u32) -> Result<String, String> {
    let rest = strings
        .get(offset as usize..)
        .ok_or_else(|| format!("string offset {offset} out of range"))?;
    let end = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or("the strings are not NUL-terminated")?;
    Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// Reads the REALS and INTEGERS sections in variable order.
struct Cursor<'a> {
    reals: &'a [u8],
    integers: &'a [u8],
    real: usize,
    integer: usize,
}

impl Cursor<'_> {
    fn real(&mut self) -> Result<f64, String> {
        let o = 8 * self.real;
        if o + 8 > self.reals.len() {
            return Err("the reals end early".into());
        }
        self.real += 1;
        Ok(f64_at(self.reals, o))
    }
    fn integer(&mut self) -> Result<i64, String> {
        let o = 4 * self.integer;
        if o + 4 > self.integers.len() {
            return Err("the integers end early".into());
        }
        self.integer += 1;
        Ok(i32_at(self.integers, o) as i64)
    }
}

impl InitFile {
    pub fn read(path: &str) -> Result<InitFile, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        InitFile::parse(&bytes).map_err(|e| format!("{path}: {e}"))
    }

    pub fn parse(d: &[u8]) -> Result<InitFile, String> {
        let sec = sections(d)?;
        let strings = sec[STRINGS].data;
        let s = |o: u32| string(strings, o);

        let m = sec[MODEL].data;
        if m.len() < 148 {
            return Err("the model section is missing".into());
        }
        let e = sec[EXPERIMENT].data;
        if e.len() < 44 {
            return Err("the experiment section is missing".into());
        }
        let experiment = Experiment {
            start_time: f64_at(e, 0),
            stop_time: f64_at(e, 8),
            step_size: f64_at(e, 16),
            tolerance: f64_at(e, 24),
            solver: s(u32_at(e, 32))?,
            output_format: s(u32_at(e, 36))?,
            variable_filter: s(u32_at(e, 40))?,
        };

        let lits = sec[LITERALS].data;
        let mut enumerations = Vec::new();
        for r in sec[ENUMERATIONS].data.chunks_exact(12) {
            let (n, first) = (u32_at(r, 4) as usize, u32_at(r, 8) as usize);
            let literals = (first..first + n)
                .map(|i| {
                    lits.get(4 * i..4 * i + 4)
                        .ok_or_else(|| "enumeration literal out of range".to_string())
                        .and_then(|b| s(u32_at(b, 0)))
                })
                .collect::<Result<_, String>>()?;
            enumerations.push(Enumeration {
                name: s(u32_at(r, 0))?,
                literals,
            });
        }

        let kinds = sec[KINDS].data;
        let n = kinds.len() / 4;
        let names: Vec<&[u8]> = sec[NAMES].data.split(|&b| b == 0).take(n).collect();
        if names.len() < n {
            return Err("fewer names than variables".into());
        }
        let files = sec[FILES]
            .data
            .chunks_exact(4)
            .map(|b| s(u32_at(b, 0)))
            .collect::<Result<Vec<_>, String>>()?;
        let (pos_table, wide) = (sec[POSITION_TABLE].data, sec[POSITION_TABLE].width == 20);
        let text_table = sec[TEXT_TABLE].data;
        let aliases = sec[ALIASES].data;
        let mut inputs = std::collections::HashMap::new();
        for r in sec[INPUTS].data.chunks_exact(8) {
            inputs.insert(u32_at(r, 0) as usize, i32_at(r, 4));
        }
        let mut cur = Cursor {
            reals: sec[REALS].data,
            integers: sec[INTEGERS].data,
            real: 0,
            integer: 0,
        };
        let mut class_start = [usize::MAX; CLASS_TYPES.len()];
        let mut class_count = [0i32; CLASS_TYPES.len()];
        let mut num_aliases = 0;
        let mut variables = Vec::with_capacity(n);
        for k in 0..n {
            let kind = u32_at(kinds, 4 * k);
            let (class_type, base_type) = ((kind & 15) as u8, (kind >> 4 & 7) as u8);
            if class_type as usize >= CLASS_TYPES.len() || base_type as usize >= BASE_TYPES.len() {
                return Err(format!("variable {k}: invalid class or base type"));
            }
            if class_start[class_type as usize] == usize::MAX {
                class_start[class_type as usize] = k;
            }
            class_count[class_type as usize] += 1;
            let flags = (kind >> 16 & 0xfff) as u16;
            let given = kind >> 28;
            let p = sec[POSITIONS].index(k)?;
            let field = |i: usize| -> Result<i32, String> {
                let o = if wide { 20 * p + 4 * i } else { 10 * p + 2 * i };
                if wide && o + 4 <= pos_table.len() {
                    Ok(i32_at(pos_table, o))
                } else if !wide && o + 2 <= pos_table.len() {
                    Ok(u16_at(pos_table, o) as i32)
                } else {
                    Err(format!("position {p} out of range"))
                }
            };
            let mut dimensions = Vec::new();
            let mut counts = [1usize; 4];
            if flags & ARRAY != 0 {
                let num_dims = cur.integer()?;
                for _ in 0..num_dims {
                    let (size, vr) = (cur.integer()?, cur.integer()?);
                    dimensions.push(if vr >= 0 {
                        Dimension::ValueReference(vr)
                    } else {
                        Dimension::Size(size)
                    });
                }
                for (a, c) in counts.iter_mut().enumerate() {
                    if given & 1 << a != 0 {
                        *c = cur.integer()? as usize;
                    }
                }
            }
            let mut attrs: [Vec<Value>; 4] = Default::default();
            for (a, values) in attrs.iter_mut().enumerate() {
                if given & 1 << a == 0 {
                    continue;
                }
                for _ in 0..counts[a] {
                    values.push(match base_type {
                        REAL => Value::Real(cur.real()?),
                        BOOLEAN => Value::Boolean(cur.integer()? != 0),
                        STRING => Value::String(s(cur.integer()? as u32)?),
                        _ => Value::Integer(cur.integer()?),
                    });
                }
            }
            let text = |i: usize| -> Result<String, String> {
                if sec[TEXTS].data.is_empty() {
                    return Ok(String::new());
                }
                let o = 16 * sec[TEXTS].index(k)? + 4 * i;
                text_table
                    .get(o..o + 4)
                    .ok_or_else(|| "text out of range".to_string())
                    .and_then(|b| s(u32_at(b, 0)))
            };
            let alias = (kind >> 12 & 3) as u8;
            let alias_variable = if alias == NO_ALIAS {
                String::new()
            } else {
                let o = 4 * num_aliases;
                num_aliases += 1;
                let target = aliases.get(o..o + 4).map(|b| i32_at(b, 0)).unwrap_or(-2);
                match target {
                    -1 => "time".to_string(),
                    t if t >= 0 && (t as usize) < n => String::from_utf8_lossy(names[t as usize]).into_owned(),
                    _ => {
                        return Err(format!(
                            "the alias variable {} has no target",
                            String::from_utf8_lossy(names[k])
                        ));
                    }
                }
            };
            let [start, min, max, nominal] = attrs;
            variables.push(Variable {
                name: String::from_utf8_lossy(names[k]).into_owned(),
                description: text(0)?,
                file_name: files.get(field(0)? as usize).cloned().unwrap_or_default(),
                unit: text(1)?,
                display_unit: text(2)?,
                declared_type: text(3)?,
                alias_variable,
                value_reference: 1000 + k as i32,
                input_index: inputs.get(&k).copied().unwrap_or(-1),
                class_index: (k - class_start[class_type as usize]) as i32,
                start_line: field(1)?,
                start_column: field(2)?,
                end_line: field(3)?,
                end_column: field(4)?,
                class_type,
                base_type,
                variability: (kind >> 7 & 3) as u8,
                causality: (kind >> 9 & 7).min(5) as u8,
                alias: alias.min(2),
                hide_result: (kind >> 14 & 3).min(2) as u8,
                flags,
                dimensions,
                start,
                min,
                max,
                nominal,
            });
        }
        let mut counts = [0i32; 19];
        for (i, class) in [0usize, 2, 4, 3, 5, 7, 6, 8, 10, 9, 11, 13, 12].iter().enumerate() {
            counts[i] = class_count[*class];
        }
        for i in 0..6 {
            counts[13 + i] = i32_at(m, 28 + 4 * i);
        }
        let mut sizes = [0i32; 24];
        for (i, size) in sizes.iter_mut().enumerate() {
            *size = i32_at(m, 52 + 4 * i);
        }
        let model = Model {
            name: s(u32_at(m, 0))?,
            identifier: s(u32_at(m, 4))?,
            description: s(u32_at(m, 8))?,
            guid: s(u32_at(m, 12))?,
            generation_tool: s(u32_at(m, 16))?,
            generation_date_and_time: s(u32_at(m, 20))?,
            omhome: s(u32_at(m, 24))?,
            counts,
            sizes,
        };
        let pool = sec[INDICES].data;
        let values = |from: usize, count: usize| -> Result<Vec<u32>, String> {
            let bytes = pool
                .get(4 * from..4 * (from + count))
                .ok_or_else(|| "indices out of range".to_string())?;
            Ok(bytes.chunks_exact(4).map(|b| u32_at(b, 0)).collect())
        };
        let mut jacobians = Vec::new();
        for r in sec[JACOBIANS].data.chunks_exact(36) {
            let name = s(u32_at(r, 0))?;
            let (columns, nnz, start) = (u32_at(r, 4) as usize, u32_at(r, 8) as usize, u32_at(r, 16) as usize);
            let (vars, eqns, entries) = (u32_at(r, 20) as usize, u32_at(r, 24) as usize, u32_at(r, 28) as usize);
            let at = u32_at(r, 32) as usize;
            let nonlinear = match vars {
                0 => None,
                _ => Some(
                    NonlinearPattern::by_variable(values(at, vars + 1)?, values(at + vars + 1, entries)?, eqns)
                        .ok_or_else(|| format!("Jacobian {name}: invalid nonlinear pattern"))?,
                ),
            };
            let (leadindex, index, color_cols) = match columns {
                0 => Default::default(),
                _ => (
                    values(start, columns + 1)?,
                    values(start + columns + 1, nnz)?,
                    values(start + columns + 1 + nnz, columns)?,
                ),
            };
            jacobians.push(Jacobian {
                name,
                leadindex,
                index,
                color_cols,
                num_colors: u32_at(r, 12),
                nonlinear,
            });
        }
        let mut nonlinear_systems = Vec::new();
        for r in sec[NONLINEAR_SYSTEMS].data.chunks_exact(40) {
            let (size, flags) = (u32_at(r, 12), u32_at(r, 16));
            let count = if flags & 4 != 0 { size as usize } else { 0 };
            nonlinear_systems.push(NonlinearSystem {
                equation_index: u32_at(r, 0),
                position: u32_at(r, 4),
                jacobian: s(u32_at(r, 8))?,
                size,
                flags,
                jacobian_index: u32_at(r, 20) as i32,
                matrix_format: u32_at(r, 24),
                equations: values(u32_at(r, 32) as usize, u32_at(r, 28) as usize)?,
                values: values(u32_at(r, 36) as usize, 3 * count)?
                    .into_iter()
                    .map(|v| v as i32)
                    .collect(),
            });
        }
        let mut linear_systems = Vec::new();
        for r in sec[LINEAR_SYSTEMS].data.chunks_exact(36) {
            let runs = values(u32_at(r, 32) as usize, 5 * u32_at(r, 28) as usize)?;
            linear_systems.push(LinearSystem {
                equation_index: u32_at(r, 0),
                position: u32_at(r, 4),
                size: u32_at(r, 8),
                nnz: u32_at(r, 12),
                matrix_format: u32_at(r, 16),
                method: u32_at(r, 20),
                jacobian_index: u32_at(r, 24) as i32,
                runs: runs
                    .chunks_exact(5)
                    .map(|v| [v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32, v[4] as i32])
                    .collect(),
            });
        }
        let mut zero_crossings = Vec::new();
        for r in sec[ZERO_CROSSINGS].data.chunks_exact(12) {
            zero_crossings.push(ZeroCrossing {
                description: s(u32_at(r, 0))?,
                equations: values(u32_at(r, 8) as usize, u32_at(r, 4) as usize)?,
            });
        }
        let relations = sec[RELATIONS]
            .data
            .chunks_exact(4)
            .map(|r| s(u32_at(r, 0)))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(InitFile {
            model,
            experiment,
            enumerations,
            variables,
            jacobians,
            nonlinear_systems,
            linear_systems,
            zero_crossings,
            relations,
        })
    }

    /// [`Equations`] of the file at `path`.
    pub fn read_equations(path: &str) -> Result<Equations, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        equations(&bytes).map_err(|e| format!("{path}: {e}"))
    }

    /// One line per variable, for tests and debugging. Attributes that are not
    /// given or have their default are left out.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let e = &self.experiment;
        let _ = writeln!(s, "model {}", self.model.name);
        let sizes: Vec<String> = COUNT_NAMES
            .iter()
            .zip(self.model.counts)
            .filter(|(_, n)| *n != 0)
            .map(|(name, n)| format!("{name}={n}"))
            .collect();
        let _ = writeln!(s, "sizes {}", sizes.join(" "));
        let _ = writeln!(
            s,
            "experiment startTime={:?} stopTime={:?} stepSize={:?} tolerance={:?} solver={} outputFormat={} variableFilter={:?}",
            e.start_time, e.stop_time, e.step_size, e.tolerance, e.solver, e.output_format, e.variable_filter
        );
        for en in &self.enumerations {
            let _ = writeln!(s, "enumeration {}({})", en.name, en.literals.join(", "));
        }
        for v in &self.variables {
            let _ = write!(
                s,
                "{} {} {} {}",
                CLASS_TYPES[v.class_type as usize],
                v.name,
                BASE_TYPES[v.base_type as usize],
                VARIABILITY[v.variability as usize]
            );
            if v.causality != 0 {
                let _ = write!(s, " causality={}", CAUSALITY[v.causality as usize]);
            }
            if v.variability == 0 && v.has(DISCRETE) {
                s.push_str(" discrete");
            }
            for (flag, name) in [
                (VALUE_CHANGEABLE, "changeable"),
                (FIXED, "fixed"),
                (PROTECTED, "protected"),
                (ENCRYPTED, "encrypted"),
                (INIT_NONLINEAR, "initNonlinear"),
                (RELATIVE_QUANTITY, "relativeQuantity"),
                (USE_NOMINAL, "useNominal"),
                (START_FROM_EQUATION, "startFromEquation"),
            ] {
                if v.has(flag) {
                    let _ = write!(s, " {name}");
                }
            }
            match v.hide_result {
                1 => s.push_str(" hideResult=false"),
                2 => s.push_str(" hideResult=true"),
                _ => {}
            }
            match v.alias {
                ALIAS => {
                    let _ = write!(s, " alias={}", v.alias_variable);
                }
                NEGATED_ALIAS => {
                    let _ = write!(s, " negatedAlias={}", v.alias_variable);
                }
                _ => {}
            }
            if !v.declared_type.is_empty() {
                let _ = write!(s, " type={}", v.declared_type);
            }
            if v.input_index >= 0 {
                let _ = write!(s, " inputIndex={}", v.input_index);
            }
            if !v.dimensions.is_empty() {
                let dims: Vec<String> = v
                    .dimensions
                    .iter()
                    .map(|d| match d {
                        Dimension::Size(n) => n.to_string(),
                        Dimension::ValueReference(vr) => format!("vr{vr}"),
                    })
                    .collect();
                let _ = write!(s, " dimensions=[{}]", dims.join(","));
            }
            for (name, values) in [
                ("start", &v.start),
                ("min", &v.min),
                ("max", &v.max),
                ("nominal", &v.nominal),
            ] {
                if !values.is_empty() {
                    let _ = write!(s, " {name}={}", values_text(values));
                }
            }
            if !v.unit.is_empty() {
                let _ = write!(s, " unit={:?}", v.unit);
            }
            if !v.display_unit.is_empty() {
                let _ = write!(s, " displayUnit={:?}", v.display_unit);
            }
            if !v.description.is_empty() {
                let _ = write!(s, " description={:?}", v.description);
            }
            s.push('\n');
        }
        s
    }

    /// The output of `-listVariables`. `override_value` gives the `-override`
    /// value of a variable; the C runtime prints the same.
    pub fn list_variables(&self, override_value: impl Fn(&str) -> Option<String>) -> String {
        let e = &self.experiment;
        let mut s = format!(
            "{{\"modelName\":{},\"generationTool\":{},\"defaultExperiment\":{{\"startTime\":{},\"stopTime\":{},\"stepSize\":{},\"tolerance\":{},\"solver\":{},\"outputFormat\":{},\"variableFilter\":{}}},\"variables\":[",
            json_string(&self.model.name),
            json_string(&self.model.generation_tool),
            json_real(e.start_time),
            json_real(e.stop_time),
            json_real(e.step_size),
            json_real(e.tolerance),
            json_string(&e.solver),
            json_string(&e.output_format),
            json_string(&e.variable_filter)
        );
        for (i, v) in self.variables.iter().enumerate() {
            s.push_str(if i == 0 { "\n" } else { ",\n" });
            let changeable = v.has(VALUE_CHANGEABLE) && v.class_type != REAL_SENSITIVITY;
            json_variable(&mut s, v, changeable.then(|| override_value(&v.name)).flatten());
        }
        s.push_str("\n]}\n");
        s
    }
}

fn json_variable(s: &mut String, v: &Variable, start: Option<String>) {
    let _ = write!(
        s,
        "{{\"name\":{},\"type\":\"{}\",\"description\":{},\"variability\":\"{}\",\"causality\":\"{}\",\"isValueChangeable\":{},\"alias\":\"{}\"",
        json_string(&v.name),
        BASE_TYPES[v.base_type as usize],
        json_string(&v.description),
        VARIABILITY[v.variability as usize],
        CAUSALITY[v.causality as usize],
        v.has(VALUE_CHANGEABLE),
        ["noAlias", "alias", "negatedAlias"][v.alias as usize]
    );
    if v.alias != NO_ALIAS {
        let _ = write!(s, ",\"aliasVariable\":{}", json_string(&v.alias_variable));
    }
    let _ = write!(
        s,
        ",\"isProtected\":{},\"isEncrypted\":{}",
        v.has(PROTECTED),
        v.has(ENCRYPTED)
    );
    if v.hide_result != 0 {
        let _ = write!(s, ",\"hideResult\":{}", v.hide_result == 2);
    }
    if !v.declared_type.is_empty() {
        let _ = write!(s, ",\"declaredType\":{}", json_string(&v.declared_type));
    }
    if v.has(ARRAY) {
        let dims: Vec<String> = v
            .dimensions
            .iter()
            .map(|d| match d {
                Dimension::Size(n) => n.to_string(),
                Dimension::ValueReference(vr) => format!("{{\"valueReference\":{vr}}}"),
            })
            .collect();
        let _ = write!(s, ",\"dimensions\":[{}]", dims.join(","));
    }
    match start {
        Some(value) => {
            let _ = write!(s, ",\"start\":{}", json_override(v, &value));
        }
        None => json_values(s, v, "start", &v.start),
    }
    json_values(s, v, "min", &v.min);
    json_values(s, v, "max", &v.max);
    if !v.unit.is_empty() {
        let _ = write!(s, ",\"unit\":{}", json_string(&v.unit));
    }
    if !v.display_unit.is_empty() {
        let _ = write!(s, ",\"displayUnit\":{}", json_string(&v.display_unit));
    }
    s.push('}');
}

fn json_values(s: &mut String, v: &Variable, name: &str, values: &[Value]) {
    if values.is_empty() {
        return;
    }
    let _ = write!(s, ",\"{name}\":");
    if v.has(ARRAY) {
        let elements: Vec<String> = values.iter().map(json_value).collect();
        let _ = write!(s, "[{}]", elements.join(","));
    } else {
        s.push_str(&json_value(&values[0]));
    }
}

/// An `-override` value with the type of `v`, else as a string.
fn json_override(v: &Variable, value: &str) -> String {
    if !v.has(ARRAY) {
        match v.base_type {
            REAL => {
                if let Ok(r) = value.parse::<f64>() {
                    return json_real(r);
                }
            }
            INTEGER | ENUMERATION => {
                if let Ok(i) = value.parse::<i64>() {
                    return i.to_string();
                }
            }
            BOOLEAN if value == "true" || value == "false" => return value.to_string(),
            _ => {}
        }
    }
    json_string(value)
}

fn json_string(t: &str) -> String {
    let mut s = String::with_capacity(t.len() + 2);
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// The shortest of C's `%.15g`, `%.16g` and `%.17g` that reads back as `r`, as
/// the C runtime prints it. JSON has no infinity or NaN: an infinity is written
/// as a number that overflows (`1e999`), NaN as null.
fn json_real(r: f64) -> String {
    if r.is_nan() {
        return "null".into();
    }
    if r.is_infinite() {
        return if r > 0.0 { "1e999" } else { "-1e999" }.into();
    }
    (15..17)
        .map(|p| c_format_g(r, p))
        .find(|t| t.parse::<f64>() == Ok(r))
        .unwrap_or_else(|| c_format_g(r, 17))
}

/// C's `%.<precision>g`.
fn c_format_g(r: f64, precision: usize) -> String {
    if r == 0.0 {
        return if r.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let e = format!("{:.*e}", precision - 1, r);
    let (mantissa, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |t: &str| -> String {
        match t.contains('.') {
            true => t.trim_end_matches('0').trim_end_matches('.').to_string(),
            false => t.to_string(),
        }
    };
    if exp < -4 || exp >= precision as i32 {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa), exp.abs())
    } else {
        trim(&format!("{:.*}", (precision as i32 - 1 - exp) as usize, r))
    }
}

fn json_value(v: &Value) -> String {
    match v {
        Value::Real(r) => json_real(*r),
        Value::Integer(i) => i.to_string(),
        Value::Boolean(b) => b.to_string(),
        Value::String(t) => json_string(t),
    }
}

/// The values as the init XML spelled them: space-separated, the String
/// elements of an array quoted.
pub fn values_plain_text(values: &[Value], is_array: bool) -> String {
    values
        .iter()
        .map(|v| match v {
            Value::Real(r) => format!("{r:?}"),
            Value::Integer(i) => i.to_string(),
            Value::Boolean(b) => b.to_string(),
            Value::String(s) if is_array => format!("\"{s}\""),
            Value::String(s) => s.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn values_text(values: &[Value]) -> String {
    let text = |v: &Value| match v {
        Value::Real(r) => format!("{r:?}"),
        Value::Integer(i) => i.to_string(),
        Value::Boolean(b) => b.to_string(),
        Value::String(t) => format!("{t:?}"),
    };
    if values.len() == 1 {
        text(&values[0])
    } else {
        format!("{{{}}}", values.iter().map(text).collect::<Vec<_>>().join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An init.bin with these sections, each of width 4.
    fn file(sections: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut d = b"OMCI".to_vec();
        d.extend((VERSION as u16).to_le_bytes());
        d.extend((sections.len() as u16).to_le_bytes());
        let mut offset = 8 + 12 * sections.len();
        for (id, data) in sections {
            d.extend((*id as u16).to_le_bytes());
            d.extend(4u16.to_le_bytes());
            d.extend((offset as u32).to_le_bytes());
            d.extend((data.len() as u32).to_le_bytes());
            offset += data.len();
        }
        for (_, data) in sections {
            d.extend(data);
        }
        d
    }

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// Variables x and y, function f, and equation 1 that defines and uses the
    /// variables `refs` names.
    fn model(refs: &[u32]) -> Vec<u8> {
        file(&[
            (STRINGS, b"f\0".to_vec()),
            (KINDS, words(&[0, 0])),
            (NAMES, b"x\0y\0".to_vec()),
            (EQUATIONS, words(&[1, EQ_SECTION_REGULAR as u32, 0, 1, 1])),
            (EQUATION_REFS, words(refs)),
            (FUNCTIONS, words(&[0])),
        ])
    }

    #[test]
    fn equations_by_index() {
        let e = equations(&model(&[2, 0])).unwrap();
        assert_eq!(e.equations.len(), 2);
        assert_eq!(e.equations[1].section, EQ_SECTION_REGULAR);
        assert_eq!(e.equations[1].defines, ["y"]);
        assert_eq!(e.equations[1].uses, ["x"]);
        assert_eq!(e.functions, ["f"]);
    }

    /// The runtime then warns and continues without the equations
    /// (`equation_info.rs`), as C does for an `_info.json` it cannot parse.
    #[test]
    fn broken_equations_are_an_error() {
        assert!(equations(&model(&[2])).unwrap_err().contains("out of range"));
        assert!(equations(&model(&[2, 10])).unwrap_err().contains("out of range"));
        assert!(InitFile::read_equations("/nonexistent/M_init.bin").is_err());
    }

    #[test]
    fn nonlinear_pattern_transpose() {
        // Equation 0 depends on variable 1; equation 1 on 0 and 2; equation 2 on 2.
        let p = NonlinearPattern::by_variable(vec![0, 1, 2, 4], vec![1, 0, 1, 2], 3).unwrap();
        assert_eq!(p.index_eqn, [0, 1, 3, 4]);
        assert_eq!(p.rows, [1, 0, 2, 2]);
        // One equation in x and lambda; an equation without entries.
        let p = NonlinearPattern::by_variable(vec![0, 1, 2], vec![0, 0], 2).unwrap();
        assert_eq!(p.index_eqn, [0, 2, 2]);
        assert_eq!(p.rows, [0, 1]);
        assert!(NonlinearPattern::by_variable(vec![0, 2], vec![0, 1], 1).is_none());
        assert!(NonlinearPattern::by_variable(vec![0, 2, 1], vec![0, 0], 1).is_none());
        assert!(NonlinearPattern::by_variable(vec![0, 1], vec![0, 0], 1).is_none());
    }

    #[test]
    fn real_as_c_prints_it() {
        for (r, t) in [
            (1.0, "1"),
            (0.1, "0.1"),
            (-2.5, "-2.5"),
            (1e-6, "1e-06"),
            (1.5e300, "1.5e+300"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (1e15, "1e+15"),
            (0.0001, "0.0001"),
            (1.0 / 3.0, "0.3333333333333333"),
            (f64::INFINITY, "1e999"),
            (f64::NAN, "null"),
        ] {
            assert_eq!(json_real(r), t, "{r:?}");
        }
    }
}
