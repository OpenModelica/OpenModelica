//! `-reconcile*` over a [`SimEngine`]: the values and the Jacobians that
//! `openmodelica_datarecon` asks for, from `SimData`.

use alloc::string::String;
use alloc::vec::Vec;

use openmodelica_datarecon as recon;
use openmodelica_datarecon::{InputFile, Jacobian, Level, Matrix, Model, Options, Variable};

use crate::driver::{RECON_ABORTED_ERR, Result, SimEngine, read_f64, uri_to_filename, write_f64};
use crate::omclog;
use crate::{ReconInfo, ReconJac, ReconVar, SimMeta};

struct EngineModel<'a> {
    e: &'a mut dyn SimEngine,
    recon: &'a ReconInfo,
    sim_data: u32,
}

impl EngineModel<'_> {
    fn values(&self, vars: &[ReconVar]) -> Result<Vec<f64>> {
        vars.iter()
            .map(|v| Ok(v.negate.apply_f64(read_f64(self.e, self.sim_data + v.off)?)))
            .collect()
    }

    /// The export fills the whole matrix, column-major.
    fn read_jacobian(&mut self, export: &str, jac: &ReconJac) -> Result<Matrix> {
        self.e.call1(export, self.sim_data)?;
        let mut m = Matrix {
            rows: jac.rows as usize,
            cols: jac.cols as usize,
            data: alloc::vec![0.0; (jac.rows * jac.cols) as usize],
        };
        for (i, slot) in m.data.iter_mut().enumerate() {
            *slot = read_f64(self.e, self.sim_data + jac.off + (i as u32) * 8)?;
        }
        Ok(m)
    }
}

impl Model for EngineModel<'_> {
    /// A wasm model's slots *are* its variables, so the writes here are the whole
    /// of it; a C model keeps `simulationInfo`'s three arrays beside them, and the
    /// host that has them runs the copies.
    fn solve(&mut self, measured: &[f64]) -> Result<()> {
        for (v, value) in self.recon.input_vars.iter().zip(measured) {
            write_f64(self.e, self.sim_data + v.off, v.negate.apply_f64(*value))?;
        }
        self.e.call1_if_present("functionReconInputs", self.sim_data)?;
        self.e.call1("functionDAE", self.sim_data)?;
        self.e.call1_if_present("functionReconSetC", self.sim_data)?;
        self.e.call1_if_present("functionReconSetB", self.sim_data)
    }

    fn setc(&mut self) -> Result<Vec<f64>> {
        self.values(&self.recon.setc_vars)
    }

    fn setb(&mut self) -> Result<Vec<f64>> {
        self.values(&self.recon.setb_vars)
    }

    fn jacobian(&mut self, which: Jacobian) -> Result<Option<Matrix>> {
        let (jac, export) = match which {
            Jacobian::F => (&self.recon.jac_f, "reconJacF"),
            Jacobian::H => (&self.recon.jac_h, "reconJacH"),
        };
        match jac {
            Some(jac) if jac.cols != 0 => self.read_jacobian(export, jac).map(Some),
            _ => Ok(None),
        }
    }

    fn log(&mut self, level: Level, message: &str) {
        match level {
            Level::Info => omclog::info(omclog::STDOUT, false, message),
            Level::Warning => omclog::warning(omclog::STDOUT, false, message),
            Level::Error => omclog::error(omclog::STDOUT, false, message),
        }
    }
}

fn info(model: &SimMeta, recon: &ReconInfo) -> recon::Info {
    let variables = |vars: &[ReconVar]| {
        vars.iter()
            .map(|v| Variable {
                name: v.name.clone(),
                display_unit: v.unit.clone(),
                comment: v.comment.clone(),
            })
            .collect()
    };
    recon::Info {
        prefix: model.prefix.clone(),
        model_name: model.model_name.clone(),
        model_file: recon.model_file.clone(),
        model_dir: recon.model_dir.clone(),
        version: recon.version.clone(),
        measured: variables(&recon.input_vars),
        unmeasured: variables(&recon.setb_vars),
        n_setc: recon.setc_vars.len(),
        n_related_boundary: recon.n_related_boundary as usize,
    }
}

/// `None` when no `-reconcile*` flag is given.
fn options() -> Option<Options> {
    let (sx, cx) = crate::simflags::with_flags(|f| (f.recon_sx.clone(), f.recon_cx.clone()));
    let file = |name: String| InputFile {
        path: uri_to_filename(&name),
        name,
    };
    let options = crate::simflags::with_flags(|f| Options {
        reconcile: f.reconcile,
        boundary: f.reconcile_boundary,
        state: f.reconcile_state,
        sx: sx.map(file),
        cx: cx.map(file),
        eps: f.recon_eps.clone(),
        input_path: f.input_path.clone(),
        output_path: f.output_path.clone(),
        log_jac: omclog::active(omclog::JAC),
    });
    (options.reconcile || options.boundary || options.state).then_some(options)
}

/// Runs the procedures that the flags select. Returns their log lines (rendered,
/// for the caller to place after the run's success line) and whether they failed.
pub fn reconcile(e: &mut dyn SimEngine, model: &SimMeta, sim_data: u32) -> (String, Result<()>) {
    let Some(options) = options() else {
        return (String::new(), Ok(()));
    };
    omclog::start_capture();
    let success = match model.recon.as_ref() {
        Some(recon) => recon::run(&info(model, recon), &options, &mut EngineModel { e, recon, sim_data }),
        None => {
            omclog::error(
                omclog::STDOUT,
                false,
                "-reconcile: the model was not translated with --preOptModules+=dataReconciliation",
            );
            false
        }
    };
    (
        omclog::take_capture(),
        if success { Ok(()) } else { Err(RECON_ABORTED_ERR) },
    )
}

/// The run itself failed: only the error report is written.
pub fn report_run_failure(e: &mut dyn SimEngine, model: &SimMeta) {
    if let (Some(options), Some(recon)) = (options(), model.recon.as_ref()) {
        recon::report_run_failure(
            &info(model, recon),
            &options,
            &mut EngineModel { e, recon, sim_data: 0 },
        );
    }
}
