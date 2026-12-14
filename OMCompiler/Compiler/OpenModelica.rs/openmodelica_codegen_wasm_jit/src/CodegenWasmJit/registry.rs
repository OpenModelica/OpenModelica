//! Process-wide state: the init files of the translated models, and the last
//! run's captured result series (the web plot API reads them).

use super::*;

/// The `_init.bin` data omc serialized in memory for each translated model.
pub(super) fn init_files() -> &'static Mutex<HashMap<String, Arc<omc_init::InitFile>>> {
    static FILES: OnceLock<Mutex<HashMap<String, Arc<omc_init::InitFile>>>> = OnceLock::new();
    FILES.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Where a captured signal's values come from: the result file under the
/// signal's own name, or one time-invariant value.
#[derive(Clone, Copy)]
pub enum SeriesData {
    File,
    Scalar(f64),
}

/// One captured result signal. Its values are read out of the result file on
/// demand ([`CapturedSim::values`]).
pub struct SimSeries {
    pub name: String,
    pub comment: String,
    pub unit: String,
    /// The unit it is preferably plotted in, a display unit of `unit`.
    pub display_unit: String,
    /// FMI's `relativeQuantity`: a difference in the unit, so a conversion to a
    /// display unit scales it but adds no offset.
    pub relative_quantity: bool,
    /// Time-invariant (parameter, constant, or computed once at initialization) —
    /// the web simulator hides these from the default plot ("all non-constant vars").
    pub constant: bool,
    /// This signal aliases the same underlying data as an earlier series (e.g.
    /// `der(h)` and `v` when `v = der(h)`): plotting one of them suffices.
    pub alias: bool,
    pub data: SeriesData,
}

/// A parameter's value after the run, with the metadata a host needs to show it
/// as an editable initial condition.
pub struct CapturedParam {
    pub name: String,
    pub comment: String,
    pub unit: String,
    pub display_unit: String,
    pub relative_quantity: bool,
    pub value: f64,
    /// Enumeration literal names (1-based index → name), empty for non-enum.
    pub enum_names: Vec<String>,
}

/// The last run's results: the per-signal metadata over the result file the run
/// wrote, which a host (the web simulator) reads a signal out of by name.
/// `series` excludes `time`.
pub struct CapturedSim {
    pub model_name: String,
    pub start_time: f64,
    pub stop_time: f64,
    pub result_file: String,
    n_rows: usize,
    /// Opened on the first read and kept for the rest.
    reader: Mutex<Option<openmodelica_result_files::ResultFile>>,
    pub series: Vec<SimSeries>,
    pub params: Vec<CapturedParam>,
    /// The units the signals and parameters name, defined: what a host needs to
    /// plot or edit a value in its display unit.
    pub units: Vec<openmodelica_sim_meta::UnitDef>,
    /// Solver counters, so a host with no stdout can tell a run that did more work
    /// from one that did the same work slower.
    pub stats: SolveStats,
}

impl CapturedSim {
    pub fn n_rows(&self) -> usize {
        self.n_rows
    }

    /// Run `f` over the result file, opening it the first time.
    fn with_file<R>(&self, f: impl FnOnce(&mut openmodelica_result_files::ResultFile) -> R) -> Option<R> {
        let mut cell = self.reader.lock().unwrap_or_else(|e| e.into_inner());
        if cell.is_none() {
            *cell = openmodelica_result_files::ResultFile::open(&self.result_file).ok();
        }
        cell.as_mut().map(f)
    }

    /// The independent `time` column.
    pub fn time(&self) -> Vec<f64> {
        self.with_file(|r| r.time().map(<[f64]>::to_vec).unwrap_or_default())
            .unwrap_or_default()
    }

    /// The result file as `format`. Its own format is handed back unconverted,
    /// so that download loses nothing; the others drop the String variables they
    /// cannot hold.
    pub fn result_as(&self, format: &str) -> std::result::Result<Vec<u8>, String> {
        if self.result_file.rsplit_once('.').is_some_and(|(_, s)| s == format) {
            return openmodelica_wasi::fs::read(&self.result_file).map_err(|e| e.to_string());
        }
        self.with_file(|r| r.write(format, Vec::new(), 0, false))
            .unwrap_or_else(|| Err(format!("cannot read the result file {}", self.result_file)))
    }

    /// The values of `series[index]` over the run (length 1 for a time-invariant
    /// signal), or `None` when out of range.
    pub fn values(&self, index: usize) -> Option<Vec<f64>> {
        let v = self.series.get(index)?;
        Some(match v.data {
            SeriesData::File => {
                let name = v.name.clone();
                self.with_file(|r| r.trajectory(&name).unwrap_or_default())
                    .unwrap_or_default()
            }
            SeriesData::Scalar(v) => vec![v],
        })
    }
}

fn last_sim() -> &'static Mutex<Option<CapturedSim>> {
    static LAST: OnceLock<Mutex<Option<CapturedSim>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

/// [`CapturedSim::result_as`] for a host, recording a failure for
/// `getErrorString()`.
pub fn last_sim_result_as(format: &str) -> Option<Vec<u8>> {
    match with_last_sim(|sim| sim.result_as(format))? {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            record_error(format!("wasm-jit: {e}"));
            None
        }
    }
}

/// Run `f` with the last captured simulation results, if any. Lets a host read
/// signal data directly out of the runtime instead of parsing a result file.
pub fn with_last_sim<R>(f: impl FnOnce(&CapturedSim) -> R) -> Option<R> {
    last_sim().lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(f)
}

/// Write `bytes` to `path`: the OS filesystem natively, or the in-memory VFS on
/// wasm (where there is no filesystem — the `.wasm` dump, `.log` and result file
/// land there for the JS host / `getSimulationResult` to read back).
pub(super) fn write_output(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    openmodelica_wasi::fs::write(path, bytes)
}

/// [`capture_last_sim`] for a run of the runtime module: what its result file and
/// `_init.bin` say about the variables.
pub(super) fn capture_file_sim(init: Option<&omc_init::InitFile>, result_file: &str) {
    *last_sim().lock().unwrap_or_else(|e| e.into_inner()) = None;
    let Ok(mut r) = openmodelica_result_files::ResultFile::open(result_file) else {
        return;
    };
    let first = |r: &mut openmodelica_result_files::ResultFile, name: &str| {
        r.trajectory(name).and_then(|v| v.first().copied()).unwrap_or(0.0)
    };
    let time_name = r.time_name().to_string();
    let distinct: HashSet<String> = r.compared_variables().into_iter().collect();
    let mut series = Vec::new();
    for name in r.variables() {
        if name == time_name {
            continue;
        }
        let constant = r.is_parameter(&name);
        let data = match constant {
            true => SeriesData::Scalar(first(&mut r, &name)),
            false => SeriesData::File,
        };
        series.push(SimSeries {
            comment: r.description(&name),
            unit: r.unit(&name),
            display_unit: r.display_unit(&name),
            relative_quantity: r.relative_quantity(&name),
            constant,
            alias: !distinct.contains(&name),
            data,
            name,
        });
    }
    let mut params = Vec::new();
    for v in init.iter().flat_map(|f| &f.variables) {
        if !v.has(omc_init::VALUE_CHANGEABLE) || v.base_type == omc_init::STRING || !r.has_variable(&v.name) {
            continue;
        }
        let enum_names = init
            .and_then(|f| f.enumerations.iter().find(|e| e.name == v.declared_type))
            .map(|e| e.literals.clone())
            .unwrap_or_default();
        params.push(CapturedParam {
            name: v.name.clone(),
            comment: v.description.clone(),
            unit: v.unit.clone(),
            display_unit: v.display_unit.clone(),
            relative_quantity: v.has(omc_init::RELATIVE_QUANTITY),
            value: first(&mut r, &v.name),
            enum_names,
        });
    }
    *last_sim().lock().unwrap_or_else(|e| e.into_inner()) = Some(CapturedSim {
        model_name: init.map(|f| f.model.name.clone()).unwrap_or_default(),
        start_time: r.start_time(),
        stop_time: r.stop_time(),
        result_file: result_file.to_string(),
        n_rows: r.nrows(),
        units: r.unit_defs(),
        reader: Mutex::new(Some(r)),
        series,
        params,
        stats: SolveStats::default(),
    });
}
