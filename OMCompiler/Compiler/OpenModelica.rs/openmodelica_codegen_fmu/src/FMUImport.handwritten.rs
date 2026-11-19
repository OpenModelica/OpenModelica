// mmtorust-replaces: importFMUModelica importFMUModelDescription

use super::*;
use arcstr::ArcStr;
use metamodelica::{List, Real, Result};
use openmodelica_text_writer::TextWriter;
use openmodelica_util::FMI::*;

pub fn importFMUModelica(fmi: FmiImport, name: ArcStr) -> Result<ArcStr> {
    let v3 = match (fmi.fmiInfo.fmiVersion.as_str(), fmi.fmiInfo.fmiType) {
        ("2.0", 1) => false,
        // FMI 3.0 numbers the interface types as flags: Model Exchange is 2.
        ("3.0", 2) => true,
        _ => return Ok(ArcStr::new()),
    };
    let mut w = TextWriter::new();
    Imp { v3 }.model_exchange(&mut w, &fmi, &name)?;
    Ok(w.out.into())
}

pub fn importFMUModelDescription(fmi: FmiImport) -> Result<ArcStr> {
    let imp = Imp {
        v3: fmi.fmiInfo.fmiVersion.as_str() == "3.0",
    };
    let mut w = TextWriter::new();
    let id = &fmi.fmiInfo.fmiModelIdentifier;
    w.lit("model ");
    w.s(id);
    w.lit("_Input_Output_FMU");
    imp.description(&mut w, &fmi.fmiInfo.fmiDescription);
    w.soft_nl();
    w.indent(2, |w| {
        imp.type_definitions(w, &fmi.fmiTypeDefinitionsList);
        w.soft_nl();
        w.lines(fmi.fmiModelVariablesList.iter(), |w, v| {
            let v = Var::of(v);
            let scalar_io = (v.causality == "input" || v.causality == "output") && v.scalar;
            if v.fmi3 == imp.v3 && v.ty != Ty::Other && scalar_io {
                imp.connector(w, &v, &fmi, true);
                w.lit(" ");
                imp.description(w, v.description);
                imp.placement(w, &v, &fmi);
                w.lit(";");
            }
        });
        w.soft_nl();
    });
    w.lit("end ");
    w.s(id);
    w.lit("_Input_Output_FMU;");
    Ok(w.out.into())
}

struct Imp {
    v3: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Ty {
    Real,
    Integer,
    Boolean,
    String,
    Enumeration,
    Other,
}

/// The FMI 2.0 records have Real value references.
#[derive(Clone, Copy)]
enum Vr {
    Real(Real),
    Int(i32),
}

enum Start<'a> {
    Real(Real),
    Integer(i32),
    Boolean(bool),
    String(&'a ArcStr),
    Reals(&'a List<Real>),
    Integers(&'a List<i32>),
    Booleans(&'a List<bool>),
    Strings(&'a List<ArcStr>),
    None,
}

/// The fields of a ModelVariables record that the import uses.
struct Var<'a> {
    ty: Ty,
    fmi3: bool,
    name: &'a ArcStr,
    description: &'a ArcStr,
    base_type: &'a ArcStr,
    variability: &'a ArcStr,
    causality: &'a ArcStr,
    has_start: bool,
    fixed: bool,
    vr: Vr,
    scalar: bool,
    x1: i32,
    x2: i32,
    y1: i32,
    y2: i32,
    start: Start<'a>,
}

impl<'a> Var<'a> {
    fn of(v: &'a ModelVariables) -> Var<'a> {
        use ModelVariables as M;
        macro_rules! var {
            ($ty:expr, $fmi3:expr, $vr:expr, $scalar:expr, $start:expr,
             $name:ident, $description:ident, $baseType:ident, $variability:ident, $causality:ident,
             $hasStartValue:ident, $isFixed:ident, $x1:ident, $x2:ident, $y1:ident, $y2:ident) => {
                Var {
                    ty: $ty,
                    fmi3: $fmi3,
                    name: $name,
                    description: $description,
                    base_type: $baseType,
                    variability: $variability,
                    causality: $causality,
                    has_start: *$hasStartValue,
                    fixed: *$isFixed,
                    vr: $vr,
                    scalar: $scalar,
                    x1: *$x1,
                    x2: *$x2,
                    y1: *$y1,
                    y2: *$y2,
                    start: $start,
                }
            };
        }
        match v {
            M::REALVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Real,
                false,
                Vr::Real(*valueReference),
                true,
                Start::Real(*startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::INTEGERVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Integer,
                false,
                Vr::Real(*valueReference),
                true,
                Start::Integer(*startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::BOOLEANVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Boolean,
                false,
                Vr::Real(*valueReference),
                true,
                Start::Boolean(*startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::STRINGVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::String,
                false,
                Vr::Real(*valueReference),
                true,
                Start::String(startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::ENUMERATIONVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Enumeration,
                false,
                Vr::Real(*valueReference),
                true,
                Start::Integer(*startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3REALVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Real,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::Reals(startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3INTEGERVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Integer,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::Integers(startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3BOOLEANVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Boolean,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::Booleans(startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3STRINGVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                startValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::String,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::Strings(startValue),
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3ENUMERATIONVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Enumeration,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::None,
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
            M::FMI3BINARYVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            }
            | M::FMI3CLOCKVARIABLE {
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                valueReference,
                dimensions,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement,
                ..
            } => var!(
                Ty::Other,
                true,
                Vr::Int(*valueReference),
                dimensions.is_empty(),
                Start::None,
                name,
                description,
                baseType,
                variability,
                causality,
                hasStartValue,
                isFixed,
                x1Placement,
                x2Placement,
                y1Placement,
                y2Placement
            ),
        }
    }
}

const TYPES: [(Ty, &str, &str); 4] = [
    (Ty::Real, "real", "Real"),
    (Ty::Integer, "integer", "Integer"),
    (Ty::Boolean, "boolean", "Boolean"),
    (Ty::String, "string", "String"),
];

impl Imp {
    /// Template text where '@' is the FMI version, 2 or 3.
    fn lit_v(&self, w: &mut TextWriter, s: &str) {
        w.lit(&s.replace('@', if self.v3 { "3" } else { "2" }));
    }

    fn vr(&self, w: &mut TextWriter, vr: Vr) {
        match vr {
            Vr::Real(r) => w.real(r),
            Vr::Int(i) => w.int(i),
        }
    }

    fn description(&self, w: &mut TextWriter, description: &str) {
        if !description.is_empty() {
            w.lit(" \"");
            w.s(description);
            w.lit("\"");
        }
    }

    /// The connector of an input or output, or the causality and type.
    fn connector(&self, w: &mut TextWriter, v: &Var, fmi: &FmiImport, with_name: bool) {
        let connector = match (v.causality.as_str(), v.base_type.as_str()) {
            ("input", ty) if fmi.generateInputConnectors => match ty {
                "Real" => Some("Modelica.Blocks.Interfaces.RealInput"),
                "Integer" => Some("Modelica.Blocks.Interfaces.IntegerInput"),
                "Boolean" => Some("Modelica.Blocks.Interfaces.BooleanInput"),
                _ => None,
            },
            ("output", ty) if fmi.generateOutputConnectors => match ty {
                "Real" => Some("Modelica.Blocks.Interfaces.RealOutput"),
                "Integer" => Some("Modelica.Blocks.Interfaces.IntegerOutput"),
                "Boolean" => Some("Modelica.Blocks.Interfaces.BooleanOutput"),
                _ => None,
            },
            _ => None,
        };
        match connector {
            Some(c) if with_name => {
                w.lit(c);
                w.lit(" ");
                w.s(v.name);
            }
            Some(c) => w.lit(c),
            None if with_name => {}
            None => {
                if !v.causality.is_empty() {
                    w.s(v.causality);
                    w.lit(" ");
                }
                w.s(v.base_type);
            }
        }
    }

    fn placement(&self, w: &mut TextWriter, v: &Var, fmi: &FmiImport) {
        if (fmi.generateInputConnectors && v.causality == "input")
            || (fmi.generateOutputConnectors && v.causality == "output")
        {
            w.lit(" annotation(Placement(transformation(extent={{");
            w.int(v.x1);
            w.lit(",");
            w.int(v.y1);
            w.lit("},{");
            w.int(v.x2);
            w.lit(",");
            w.int(v.y2);
            w.lit("}})))");
        }
    }

    fn type_definitions(&self, w: &mut TextWriter, types: &List<TypeDefinitions>) {
        w.lines(types.iter(), |w, t| {
            w.lit("type ");
            w.s(&t.name);
            w.lit(" = enumeration(\n");
            w.indent(2, |w| {
                w.iter(t.items.iter(), ",\n", |w, item| w.s(&item.name));
                w.lit(");");
            });
        });
    }

    fn model_name(&self, w: &mut TextWriter, fmi: &FmiImport, name: &str) {
        if name.is_empty() {
            w.s(&fmi.fmiInfo.fmiModelIdentifier);
            w.lit("_");
            w.s(&getFMIType(&fmi.fmiInfo));
            w.lit("_FMU");
        } else {
            w.s(name);
        }
    }

    /// A comma-separated list of the value references (`what` 1), names (2)
    /// or input names (3) of the variables of a type and causality.
    fn vars(&self, fmi: &FmiImport, ty: Ty, causality: &str, dependent: bool, what: u8) -> String {
        let mut w = TextWriter::new();
        w.iter(fmi.fmiModelVariablesList.iter(), ", ", |w, v| {
            let v = Var::of(v);
            let matches = v.ty == ty
                && match causality {
                    "parameter" if dependent => {
                        v.fmi3 == self.v3 && v.causality == "parameter" && !v.has_start && !v.fixed
                    }
                    "parameter" => v.fmi3 == self.v3 && v.causality == "parameter" && v.has_start,
                    "input" => v.causality == "input",
                    _ => v.variability.is_empty() && (v.causality.is_empty() || v.causality == "output"),
                };
            match what {
                _ if !matches => {}
                1 => self.vr(w, v.vr),
                2 => w.s(v.name),
                _ if causality == "input" => {
                    w.lit("fmi_input_");
                    w.s(v.name);
                }
                _ => {}
            }
        });
        w.out
    }

    fn start2(&self, w: &mut TextWriter, v: &Var, fmi: &FmiImport) {
        if v.ty == Ty::Enumeration {
            if v.has_start {
                let Start::Integer(i) = v.start else { return };
                w.lit(" = map_");
                w.s(&enumeration_type(fmi, v.base_type));
                w.lit("_from_integer(");
                w.int(i);
                w.lit(")");
            }
            return;
        }
        if v.causality != "parameter" {
            return;
        }
        match (v.has_start, v.fixed) {
            (true, true) => {
                w.lit(" = ");
                self.start_value(w, &v.start);
            }
            (true, false) => {
                w.lit("(start=");
                self.start_value(w, &v.start);
                w.lit(",fixed=false)");
            }
            (false, true) => w.lit("(fixed=true)"),
            (false, false) => w.lit("(fixed=false)"),
        }
    }

    fn start3(&self, w: &mut TextWriter, v: &Var) {
        let first = match v.start {
            Start::Reals(l) => l.iter().next().map(|r| Start::Real(*r)),
            Start::Integers(l) => l.iter().next().map(|i| Start::Integer(*i)),
            Start::Booleans(l) => l.iter().next().map(|b| Start::Boolean(*b)),
            Start::Strings(l) => l.iter().next().map(Start::String),
            _ => None,
        };
        let parameter = v.causality == "parameter";
        match first {
            None if parameter => w.lit(if v.fixed { "(fixed=true)" } else { "(fixed=false)" }),
            None => {}
            Some(start) if parameter && v.fixed => {
                w.lit(" = ");
                self.start_value(w, &start);
            }
            Some(start) if !v.fixed => {
                w.lit("(start=");
                self.start_value(w, &start);
                w.lit(",fixed=false)");
            }
            Some(_) => {}
        }
    }

    fn start_value(&self, w: &mut TextWriter, start: &Start) {
        match start {
            Start::Real(r) => w.real(*r),
            Start::Integer(i) => w.int(*i),
            Start::Boolean(b) => w.bool(*b),
            Start::String(s) => {
                w.lit("\"");
                w.s(s);
                w.lit("\"");
            }
            _ => {}
        }
    }

    /// A declaration of the model for each variable of the FMU.
    fn model_variables(&self, w: &mut TextWriter, fmi: &FmiImport) {
        w.lines(fmi.fmiModelVariablesList.iter(), |w, v| {
            let v = Var::of(v);
            if v.fmi3 != self.v3 || v.ty == Ty::Other || (v.ty == Ty::Real && v.causality == "independent") {
                return;
            }
            if !v.variability.is_empty() {
                w.s(v.variability);
                w.lit(" ");
            }
            self.connector(w, &v, fmi, false);
            w.lit(" ");
            w.s(v.name);
            if !self.v3 {
                self.start2(w, &v, fmi);
            } else if v.ty != Ty::Enumeration {
                self.start3(w, &v);
            }
            self.description(w, v.description);
            self.placement(w, &v, fmi);
            w.lit(";");
        });
    }

    fn mapping_functions(&self, w: &mut TextWriter, types: &List<TypeDefinitions>) {
        w.lines(types.iter(), |w, t| {
            w.lit("function map_");
            w.s(&t.name);
            w.lit("_from_integer\n  input Integer i;\n");
            w.indent(2, |w| {
                w.lit("output ");
                w.s(&t.name);
                w.lit(" outType;\n");
            });
            w.lit("algorithm\n");
            w.indent(2, |w| {
                w.lines(t.items.iter().enumerate(), |w, (i, item)| {
                    w.lit(if i == 0 { "if i == " } else { "elseif i == " });
                    w.int(i as i64 + 1);
                    w.lit(" then outType := ");
                    w.s(&t.name);
                    w.lit(".");
                    w.s(&item.name);
                    w.lit(";");
                });
                w.soft_nl();
                if t.items.len() > 1 {
                    w.lit("end if;");
                }
                w.soft_nl();
            });
            w.lit("end map_");
            w.s(&t.name);
            w.lit("_from_integer;");
        });
    }

    fn array_mapping_functions(&self, w: &mut TextWriter, types: &List<TypeDefinitions>) {
        w.lines(types.iter(), |w, t| {
            w.lit("function map_");
            w.s(&t.name);
            w.lit("_from_integers\n  input Integer fromInt[size(fromInt, 1)];\n");
            w.indent(2, |w| {
                w.lit("output ");
                w.s(&t.name);
                w.lit(" toEnum[size(fromInt, 1)];\n");
            });
            w.lit("protected\n  Integer n = size(fromInt, 1);\nalgorithm\n  for i in 1:n loop\n");
            w.indent(4, |w| {
                w.lit("toEnum[i] := map_");
                w.s(&t.name);
                w.lit("_from_integer(fromInt[i]);\n");
            });
            w.lit("  end for;\nend map_");
            w.s(&t.name);
            w.lit("_from_integers;");
        });
    }

    fn model_exchange(&self, w: &mut TextWriter, fmi: &FmiImport, name: &str) -> Result<()> {
        let info = &fmi.fmiInfo;
        let vars = |causality, dependent, what| TYPES.map(|(t, _, _)| self.vars(fmi, t, causality, dependent, what));
        let param_vrs = vars("parameter", false, 1);
        let param_names = vars("parameter", false, 2);
        let dep_vrs = vars("parameter", true, 1);
        let dep_names = vars("parameter", true, 2);
        let in_vrs = vars("input", false, 1);
        let in_names = vars("input", false, 2);
        let in_returns = vars("input", false, 3);
        let out_vrs = vars("output", false, 1);
        let out_names = vars("output", false, 2);
        let n_inputs = TYPES.map(|(t, _, _)| {
            fmi.fmiModelVariablesList
                .iter()
                .filter(|v| {
                    let v = Var::of(v);
                    v.ty == t && v.causality == "input"
                })
                .count() as i32
        });
        let n_states = info.fmiNumberOfContinuousStates.len() as i32;
        let n_indicators = info.fmiNumberOfEventIndicators.len() as i32;

        w.lit("model ");
        self.model_name(w, fmi, name);
        self.description(w, &info.fmiDescription);
        w.soft_nl();
        w.indent(2, |w| {
            self.type_definitions(w, &fmi.fmiTypeDefinitionsList);
            w.soft_nl();
            w.lit("constant String fmuWorkingDir = \"");
            w.s(&fmi.fmuWorkingDirectory);
            w.lit("\";\nparameter Integer logLevel = ");
            w.int(fmi.fmiLogLevel);
            w.lit(" \"log level used during the loading of FMU\" annotation (Dialog(tab=\"FMI\", group=\"Enable logging\"));\nparameter Boolean debugLogging = ");
            w.bool(fmi.fmiDebugOutput);
            w.lit(" \"enables the FMU simulation logging\" annotation (Dialog(tab=\"FMI\", group=\"Enable logging\"));\n");
            self.model_variables(w, fmi);
            w.soft_nl();
        });
        w.lit("protected\n");
        w.indent(2, |w| {
            self.lit_v(
                w,
                "FMI@ModelExchange fmi@me = FMI@ModelExchange(logLevel, fmuWorkingDir, \"",
            );
            w.s(&info.fmiModelIdentifier);
            w.lit("\", debugLogging);\nconstant Integer numberOfContinuousStates = ");
            w.int(n_states);
            w.lit(DECLARATIONS_1);
            w.int(n_indicators);
            w.lit(DECLARATIONS_2);
            for (i, (_, ty, modelica)) in TYPES.iter().enumerate() {
                if !in_vrs[i].is_empty() {
                    w.lit(modelica);
                    w.lit(" ");
                    w.lit(ty);
                    w.lit("InputVariables[");
                    w.int(n_inputs[i]);
                    w.lit("];");
                    w.soft_nl();
                    w.lit(modelica);
                    w.lit(" ");
                    w.s(&in_returns[i]);
                    w.lit(";");
                    w.soft_nl();
                }
            }
            for (i, (_, ty, modelica)) in TYPES.iter().enumerate() {
                if !in_vrs[i].is_empty() {
                    w.lit(modelica);
                    w.lit(" ");
                    w.lit(ty);
                    w.lit("EventInputVariables[");
                    w.int(n_inputs[i]);
                    w.lit("](each fixed=true);");
                    w.soft_nl();
                }
            }
            w.lit(DECLARATIONS_3);
        });
        w.lit("initial equation\n");
        w.indent(2, |w| {
            if n_states > 0 {
                self.lit_v(w, "fmi_x = fmi@Functions.fmi@GetContinuousStates(fmi@me, numberOfContinuousStates, flowParamsStart+flowInitialized);");
            }
            w.soft_nl();
        });
        self.lit_v(
            w,
            if self.v3 {
                INITIAL_ALGORITHM_3
            } else {
                INITIAL_ALGORITHM_2
            },
        );
        w.indent(2, |w| {
            for (i, (_, _, modelica)) in TYPES.iter().enumerate() {
                if !param_vrs[i].is_empty() {
                    self.lit_v(w, "flowParamsStart := fmi@Functions.fmi@Set");
                    w.lit(modelica);
                    self.lit_v(w, "Parameter(fmi@me, {");
                    w.s(&param_vrs[i]);
                    w.lit("}, {");
                    w.s(&param_names[i]);
                    w.lit("});");
                    w.soft_nl();
                }
            }
            self.lit_v(w, INITIALIZED);
        });
        w.lit("initial equation\n");
        w.indent(2, |w| {
            for (i, (_, _, modelica)) in TYPES.iter().enumerate() {
                if !dep_vrs[i].is_empty() {
                    w.lit("{");
                    w.s(&dep_names[i]);
                    self.lit_v(w, "} = fmi@Functions.fmi@Get");
                    w.lit(modelica);
                    self.lit_v(w, "(fmi@me, {");
                    w.s(&dep_vrs[i]);
                    w.lit("}, flowInitialized);");
                    w.soft_nl();
                }
            }
        });
        self.lit_v(w, ALGORITHM);
        w.indent(2, |w| {
            for (i, (_, ty, modelica)) in TYPES.iter().enumerate() {
                if !in_vrs[i].is_empty() {
                    w.lit(ty);
                    self.lit_v(w, "InputVariables := fmi@Functions.fmi@Set");
                    w.lit(modelica);
                    self.lit_v(w, "(fmi@me, {");
                    w.s(&in_vrs[i]);
                    w.lit("}, {");
                    w.s(&in_names[i]);
                    w.lit("});");
                    w.soft_nl();
                }
            }
        });
        w.lit("equation\n");
        w.indent(2, |w| {
            for (i, (_, ty, _)) in TYPES.iter().enumerate() {
                if !in_vrs[i].is_empty() {
                    w.lit("{");
                    w.s(&in_returns[i]);
                    w.lit("} = ");
                    w.lit(ty);
                    w.lit("InputVariables;");
                    w.soft_nl();
                }
            }
            self.lit_v(w, EQUATIONS);
            for (i, (_, _, modelica)) in TYPES.iter().enumerate() {
                if !(out_names[i].is_empty() && out_vrs[i].is_empty()) {
                    w.lit("{");
                    w.s(&out_names[i]);
                    self.lit_v(w, "} = fmi@Functions.fmi@Get");
                    w.lit(modelica);
                    self.lit_v(w, "(fmi@me, {");
                    w.s(&out_vrs[i]);
                    w.lit("}, flowStatesInputs);");
                    w.soft_nl();
                }
            }
            for v in fmi.fmiModelVariablesList.iter() {
                let v = Var::of(v);
                if v.ty == Ty::Enumeration
                    && v.variability.is_empty()
                    && (v.causality.is_empty() || v.causality == "output")
                {
                    w.lit("{");
                    w.s(v.name);
                    w.lit("} = map_");
                    w.s(&enumeration_type(fmi, v.base_type));
                    self.lit_v(w, "_from_integers(fmi@Functions.fmi@GetInteger(fmi@me, {");
                    self.vr(w, v.vr);
                    w.lit("}, flowStatesInputs));");
                    w.nl();
                }
            }
            w.soft_nl();
            self.lit_v(
                w,
                "callEventUpdate = fmi@Functions.fmi@StepEvent(fmi@me, flowStatesInputs);\n/* No zero-crossing function needs flowStepCompleted. Thus the solver calls\n   fmi@CompletedIntegratorStep only after the event location of a step. */\nflowStepCompleted = fmi@Functions.fmi@CompletedIntegratorStep(fmi@me, flowStatesInputs+flowTime);\n",
            );
        });
        w.lit("algorithm\n");
        if n_indicators > 0 {
            w.indent(2, |w| {
                w.lit("when {");
                w.iter(info.fmiNumberOfEventIndicators.iter(), " or ", |w, i| {
                    w.lit("change(fmi_z_positive[");
                    w.int(*i);
                    w.lit("])");
                });
                w.lit(", triggerDSSEvent > flowStatesInputs, pre(nextEventTime) < time");
                discrete_input_changes(w, fmi);
                w.lit(", terminal()} then");
            });
        } else {
            w.lit("  when {triggerDSSEvent > flowStatesInputs, pre(nextEventTime) < time");
            discrete_input_changes(w, fmi);
            w.lit(", terminal()} then");
        }
        w.soft_nl();
        self.lit_v(w, "    fmi@Functions.fmi@StartEventUpdate(fmi@me);\n");
        w.indent(4, |w| {
            for (i, (_, ty, modelica)) in TYPES.iter().enumerate() {
                if !in_vrs[i].is_empty() {
                    w.lit(ty);
                    self.lit_v(w, "EventInputVariables := fmi@Functions.fmi@Set");
                    w.lit(modelica);
                    self.lit_v(w, "(fmi@me, {");
                    w.s(&in_vrs[i]);
                    w.lit("}, {");
                    w.s(&in_names[i]);
                    w.lit("});");
                    w.soft_nl();
                }
            }
            self.lit_v(w, "newStatesAvailable := fmi@Functions.fmi@EndEventUpdate(fmi@me);\nnextEventTime := fmi@Functions.fmi@nextEventTime(fmi@me, flowStatesInputs);\nif fmi@Functions.fmi@TerminateSimulation(fmi@me, flowStatesInputs) then\n  terminate(\"The FMU requested to terminate the simulation.\");\nend if;\n");
        });
        if n_states > 0 {
            self.lit_v(w, "    if newStatesAvailable then\n      fmi_x_new := fmi@Functions.fmi@GetContinuousStates(fmi@me, numberOfContinuousStates, flowStatesInputs);\n");
            w.indent(6, |w| {
                w.lines(info.fmiNumberOfContinuousStates.iter(), |w, i| {
                    w.lit("reinit(fmi_x[");
                    w.int(*i);
                    w.lit("], fmi_x_new[");
                    w.int(*i);
                    w.lit("]);");
                });
                w.soft_nl();
            });
            w.lit("    end if;");
        }
        w.soft_nl();
        w.lit("  end when;\n");
        w.indent(2, |w| {
            let experiment = &fmi.fmiExperimentAnnotation;
            w.lit("annotation(experiment(StartTime=");
            w.real(experiment.fmiExperimentStartTime);
            w.lit(", StopTime=");
            w.real(experiment.fmiExperimentStopTime);
            w.lit(", Tolerance=");
            w.real(experiment.fmiExperimentTolerance);
            self.lit_v(w, ICON);
        });
        self.lit_v(w, EXTERNAL_OBJECT);
        w.indent(2, |w| {
            self.mapping_functions(w, &fmi.fmiTypeDefinitionsList);
            w.soft_nl();
            w.nl();
            self.array_mapping_functions(w, &fmi.fmiTypeDefinitionsList);
            w.soft_nl();
            let mut functions = String::from(FUNCTIONS_HEAD);
            if !self.v3 {
                functions.push_str(SETUP_EXPERIMENT);
            }
            functions.push_str(SET_TIME);
            if self.v3 {
                functions.push_str(ENTER_INITIALIZATION_3_COMMENT);
            }
            functions.push_str("    input FMI@ModelExchange fmi@me;\n");
            if self.v3 {
                functions.push_str(SETUP_INPUTS);
            }
            functions.push_str(ENTER_INITIALIZATION);
            if self.v3 {
                functions.push_str(", inToleranceDefined, inTolerance, inStartTime, inStopTimeDefined, inStopTime");
            }
            functions.push_str(FUNCTIONS_TAIL);
            self.lit_v(w, &functions);
        });
        w.lit("end ");
        self.model_name(w, fmi, name);
        w.lit(";");
        Ok(())
    }
}

/// The name of the enumeration type `base_type`, or "".
/// A change of an Integer, Boolean or String input is an event of the FMU: the
/// input can only be set in Event Mode.
fn discrete_input_changes(w: &mut TextWriter, fmi: &FmiImport) {
    for v in fmi.fmiModelVariablesList.iter() {
        let v = Var::of(v);
        if v.causality == "input" && matches!(v.ty, Ty::Integer | Ty::Boolean | Ty::String) {
            w.lit(", change(");
            w.s(v.name);
            w.lit(")");
        }
    }
}

fn enumeration_type(fmi: &FmiImport, base_type: &str) -> ArcStr {
    fmi.fmiTypeDefinitionsList
        .iter()
        .find(|t| t.name == base_type)
        .map_or_else(ArcStr::new, |t| t.name.clone())
}

const DECLARATIONS_1: &str = r#";
Real fmi_x[numberOfContinuousStates] "States";
Real fmi_x_new[numberOfContinuousStates](each fixed=true) "New States";
constant Integer numberOfEventIndicators = "#;
const DECLARATIONS_2: &str = r#";
Real fmi_z[numberOfEventIndicators] "Events Indicators";
Boolean fmi_z_positive[numberOfEventIndicators](each fixed=true);
parameter Real flowStartTime(fixed=false);
Real flowTime;
parameter Real flowEnterInitialization(fixed=false);
parameter Real flowInitialized(fixed=false);
parameter Real flowParamsStart(fixed=false);
parameter Real flowInitInputs(fixed=false);
Real flowStatesInputs;
"#;
const DECLARATIONS_3: &str = r#"Boolean callEventUpdate;
Real flowStepCompleted;
Boolean newStatesAvailable(fixed = true);
Real triggerDSSEvent;
parameter Real initialNextEventTime(fixed = false);
Real nextEventTime(start = initialNextEventTime, fixed = true);
"#;
const INITIAL_ALGORITHM_2: &str = r#"initial algorithm
  flowParamsStart := 1;
  flowInitInputs := 1;
  flowStartTime := fmi@Functions.fmi@SetupExperiment(fmi@me, false, 0.0, time, false, 0.0, flowParamsStart+flowInitInputs);
  flowEnterInitialization := fmi@Functions.fmi@EnterInitialization(fmi@me, flowParamsStart+flowInitInputs+flowStartTime);
  /* the parameters must be set while the FMU is still in Initialization Mode,
     otherwise the FMU computes its calculated parameters from the default values */
"#;
const INITIAL_ALGORITHM_3: &str = r#"initial algorithm
  flowParamsStart := 1;
  flowInitInputs := 1;
  flowStartTime := flowParamsStart+flowInitInputs;
  flowEnterInitialization := fmi@Functions.fmi@EnterInitialization(fmi@me, false, 0.0, time, false, 0.0, flowParamsStart+flowInitInputs);
  /* the parameters must be set while the FMU is still in Initialization Mode,
     otherwise the FMU computes its calculated parameters from the default values */
"#;
const INITIALIZED: &str = r#"flowInitialized := fmi@Functions.fmi@ExitInitialization(fmi@me, flowParamsStart+flowInitInputs+flowStartTime+flowEnterInitialization);
initialNextEventTime := fmi@Functions.fmi@nextEventTime(fmi@me, flowInitialized);
"#;
const ALGORITHM: &str = r#"algorithm
  flowTime := if not initial() then fmi@Functions.fmi@SetTime(fmi@me, time, flowInitialized) else time;
  /* algorithm section ensures that inputs to fmi (if any) are set directly after the new time is set */
"#;
const EQUATIONS: &str = r#"flowStatesInputs = fmi@Functions.fmi@SetContinuousStates(fmi@me, fmi_x, flowParamsStart + flowTime);
der(fmi_x) = fmi@Functions.fmi@GetDerivatives(fmi@me, numberOfContinuousStates, flowStatesInputs);
fmi_z  = fmi@Functions.fmi@GetEventIndicators(fmi@me, numberOfEventIndicators, flowStatesInputs);
for i in 1:size(fmi_z,1) loop
  fmi_z_positive[i] = if not terminal() then fmi_z[i] > 0 else pre(fmi_z_positive[i]);
end for;

triggerDSSEvent = noEvent(if callEventUpdate then flowStatesInputs+1.0 else flowStatesInputs-1.0);

"#;
const ICON: &str = r#"));
annotation (Icon(graphics={
    Rectangle(
      extent={{-100,100},{100,-100}},
      lineColor={0,0,0},
      fillColor={240,240,240},
      fillPattern=FillPattern.Solid,
      lineThickness=0.5),
    Text(
      extent={{-100,40},{100,0}},
      lineColor={0,0,0},
      textString="%name"),
    Text(
      extent={{-100,-50},{100,-90}},
      lineColor={0,0,0},
      textString="V@.0")}));
"#;
const EXTERNAL_OBJECT: &str = r#"protected
  class FMI@ModelExchange
    extends ExternalObject;
      function constructor
        input Integer logLevel;
        input String workingDirectory;
        input String instanceName;
        input Boolean debugLogging;
        output FMI@ModelExchange fmi@me;
        external "C" fmi@me = FMI@ModelExchangeConstructor_OMC(logLevel, workingDirectory, instanceName, debugLogging) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
      end constructor;

      function destructor
        input FMI@ModelExchange fmi@me;
        external "C" FMI@ModelExchangeDestructor_OMC(fmi@me) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
      end destructor;
  end FMI@ModelExchange;

"#;
const ENTER_INITIALIZATION_3_COMMENT: &str = r#"    "FMI 3.0 folded what fmi2SetupExperiment carried into fmi@EnterInitializationMode."
"#;
const SETUP_INPUTS: &str = r#"    input Boolean inToleranceDefined;
    input Real inTolerance;
    input Real inStartTime;
    input Boolean inStopTimeDefined;
    input Real inStopTime;
"#;
const FUNCTIONS_HEAD: &str = r#"
package fmi@Functions
"#;
const SETUP_EXPERIMENT: &str = r#"  function fmi@SetupExperiment
    input FMI@ModelExchange fmi@me;
    input Boolean inToleranceDefined;
    input Real inTolerance;
    input Real inStartTime;
    input Boolean inStopTimeDefined;
    input Real inStopTime;
    input Real inFlow;
    output Real outFlow = inFlow;
    external "C" fmi@SetupExperiment_OMC(fmi@me, inToleranceDefined, inTolerance, inStartTime, inStopTimeDefined, inStopTime) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetupExperiment;

"#;
const SET_TIME: &str = r#"  function fmi@SetTime
    input FMI@ModelExchange fmi@me;
    input Real inTime;
    input Real inFlow;
    output Real outFlow = inFlow;
    external "C" fmi@SetTime_OMC(fmi@me, inTime) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetTime;

  function fmi@EnterInitialization
"#;
const ENTER_INITIALIZATION: &str = r#"    input Real inFlowVariable;
    output Real outFlowVariable = inFlowVariable;
    external "C" fmi@EnterInitializationModel_OMC(fmi@me"#;
const FUNCTIONS_TAIL: &str = r#") annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@EnterInitialization;

  function fmi@ExitInitialization
    input FMI@ModelExchange fmi@me;
    input Real inFlowVariable;
    output Real outFlowVariable = inFlowVariable;
    external "C" fmi@ExitInitializationModel_OMC(fmi@me) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@ExitInitialization;

  function fmi@GetContinuousStates
    input FMI@ModelExchange fmi@me;
    input Integer numberOfContinuousStates;
    input Real inFlowParams;
    output Real fmi_x[numberOfContinuousStates];
    external "C" fmi@GetContinuousStates_OMC(fmi@me, numberOfContinuousStates, inFlowParams, fmi_x) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetContinuousStates;

  function fmi@SetContinuousStates
    input FMI@ModelExchange fmi@me;
    input Real fmi_x[:];
    input Real inFlowParams;
    output Real outFlowStates;
    external "C" outFlowStates = fmi@SetContinuousStates_OMC(fmi@me, size(fmi_x, 1), inFlowParams, fmi_x) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetContinuousStates;

  function fmi@GetDerivatives
    input FMI@ModelExchange fmi@me;
    input Integer numberOfContinuousStates;
    input Real inFlowStates;
    output Real fmi_x[numberOfContinuousStates];
    external "C" fmi@GetDerivatives_OMC(fmi@me, numberOfContinuousStates, inFlowStates, fmi_x) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetDerivatives;

  function fmi@GetEventIndicators
    input FMI@ModelExchange fmi@me;
    input Integer numberOfEventIndicators;
    input Real inFlowStates;
    output Real fmi_z[numberOfEventIndicators];
    external "C" fmi@GetEventIndicators_OMC(fmi@me, numberOfEventIndicators, inFlowStates, fmi_z) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetEventIndicators;

  function fmi@GetReal
    input FMI@ModelExchange fmi@me;
    input Real realValuesReferences[:];
    input Real inFlowStatesInput;
    output Real realValues[size(realValuesReferences, 1)];
    external "C" fmi@GetReal_OMC(fmi@me, size(realValuesReferences, 1), realValuesReferences, inFlowStatesInput, realValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetReal;

  function fmi@SetReal
    input FMI@ModelExchange fmi@me;
    input Real realValueReferences[:];
    input Real realValues[size(realValueReferences, 1)];
    output Real outValues[size(realValueReferences, 1)] = realValues;
    external "C" fmi@SetReal_OMC(fmi@me, size(realValueReferences, 1), realValueReferences, realValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetReal;

  function fmi@SetRealParameter
    input FMI@ModelExchange fmi@me;
    input Real realValueReferences[:];
    input Real realValues[size(realValueReferences, 1)];
    output Real out_Value = 1;
    external "C" fmi@SetReal_OMC(fmi@me, size(realValueReferences, 1), realValueReferences, realValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetRealParameter;

  function fmi@GetInteger
    input FMI@ModelExchange fmi@me;
    input Real integerValueReferences[:];
    input Real inFlowStatesInput;
    output Integer integerValues[size(integerValueReferences, 1)];
    external "C" fmi@GetInteger_OMC(fmi@me, size(integerValueReferences, 1), integerValueReferences, inFlowStatesInput, integerValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetInteger;

  function fmi@SetInteger
    input FMI@ModelExchange fmi@me;
    input Real integerValuesReferences[:];
    input Integer integerValues[size(integerValuesReferences, 1)];
    output Integer outValues[size(integerValuesReferences, 1)] = integerValues;
    external "C" fmi@SetInteger_OMC(fmi@me, size(integerValuesReferences, 1), integerValuesReferences, integerValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetInteger;

  function fmi@SetIntegerParameter
    input FMI@ModelExchange fmi@me;
    input Real integerValuesReferences[:];
    input Integer integerValues[size(integerValuesReferences, 1)];
    output Real out_Value = 1;
    external "C" fmi@SetInteger_OMC(fmi@me, size(integerValuesReferences, 1), integerValuesReferences, integerValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetIntegerParameter;

  function fmi@GetBoolean
    input FMI@ModelExchange fmi@me;
    input Real booleanValuesReferences[:];
    input Real inFlowStatesInput;
    output Boolean booleanValues[size(booleanValuesReferences, 1)];
    external "C" fmi@GetBoolean_OMC(fmi@me, size(booleanValuesReferences, 1), booleanValuesReferences, inFlowStatesInput, booleanValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetBoolean;

  function fmi@SetBoolean
    input FMI@ModelExchange fmi@me;
    input Real booleanValueReferences[:];
    input Boolean booleanValues[size(booleanValueReferences, 1)];
    output Boolean outValues[size(booleanValueReferences, 1)] = booleanValues;
    external "C" fmi@SetBoolean_OMC(fmi@me, size(booleanValueReferences, 1), booleanValueReferences, booleanValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetBoolean;

  function fmi@SetBooleanParameter
    input FMI@ModelExchange fmi@me;
    input Real booleanValueReferences[:];
    input Boolean booleanValues[size(booleanValueReferences, 1)];
    output Real out_Value = 1;
    external "C" fmi@SetBoolean_OMC(fmi@me, size(booleanValueReferences, 1), booleanValueReferences, booleanValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetBooleanParameter;

  function fmi@GetString
    input FMI@ModelExchange fmi@me;
    input Real stringValuesReferences[:];
    input Real inFlowStatesInput;
    output String stringValues[size(stringValuesReferences, 1)];
    external "C" fmi@GetString_OMC(fmi@me, size(stringValuesReferences, 1), stringValuesReferences, inFlowStatesInput, stringValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@GetString;

  function fmi@SetString
    input FMI@ModelExchange fmi@me;
    input Real stringValueReferences[:];
    input String stringValues[size(stringValueReferences, 1)];
    output String outValues[size(stringValueReferences, 1)] = stringValues;
    external "C" fmi@SetString_OMC(fmi@me, size(stringValueReferences, 1), stringValueReferences, stringValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetString;

  function fmi@SetStringParameter
    input FMI@ModelExchange fmi@me;
    input Real stringValueReferences[:];
    input String stringValues[size(stringValueReferences, 1)];
    output Real out_Value = 1;
    external "C" fmi@SetString_OMC(fmi@me, size(stringValueReferences, 1), stringValueReferences, stringValues) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@SetStringParameter;

  function fmi@StartEventUpdate
    input FMI@ModelExchange fmi@me;
    external "C" fmi@StartEventUpdate_OMC(fmi@me) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@StartEventUpdate;

  function fmi@EndEventUpdate
    input FMI@ModelExchange fmi@me;
    output Boolean outNewStatesAvailable;
    external "C" outNewStatesAvailable = fmi@EndEventUpdate_OMC(fmi@me) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@EndEventUpdate;

  function fmi@nextEventTime
    input FMI@ModelExchange fmi@me;
    input Real inFlowStates;
    output Real outNewnextTime;
    external "C" outNewnextTime = fmi@nextEventTime_OMC(fmi@me, inFlowStates) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@nextEventTime;

  function fmi@TerminateSimulation
    input FMI@ModelExchange fmi@me;
    input Real inFlowStates;
    output Boolean outTerminateSimulation;
    external "C" outTerminateSimulation = fmi@TerminateSimulation_OMC(fmi@me, inFlowStates) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@TerminateSimulation;

  function fmi@CompletedIntegratorStep
    input FMI@ModelExchange fmi@me;
    input Real inFlowStates;
    output Real outFlowStates;
    external "C" outFlowStates = fmi@CompletedIntegratorStep_OMC(fmi@me, inFlowStates) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@CompletedIntegratorStep;

  function fmi@StepEvent
    input FMI@ModelExchange fmi@me;
    input Real inFlowStates;
    output Boolean outCallEventUpdate;
    external "C" outCallEventUpdate = fmi@StepEvent_OMC(fmi@me, inFlowStates) annotation(Library = {"OpenModelicaFMIRuntimeC", "fmilib"});
  end fmi@StepEvent;
end fmi@Functions;
"#;
