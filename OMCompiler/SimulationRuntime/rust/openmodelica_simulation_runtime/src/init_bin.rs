//! `<prefix>_init.bin`, read by `openmodelica_init_file`, as the attribute maps
//! [`InitXml`] that `model_data` consumes.

use std::collections::HashMap;

use omc_init::{self as init, InitFile};

use crate::model_data::{InitXml, XmlVar};

pub fn convert(f: InitFile) -> InitXml {
    let m = &f.model;
    let mut md: HashMap<String, String> = [
        ("modelName", &m.name),
        ("modelIdentifier", &m.identifier),
        ("description", &m.description),
        ("guid", &m.guid),
        ("generationTool", &m.generation_tool),
        ("generationDateAndTime", &m.generation_date_and_time),
        ("OPENMODELICAHOME", &m.omhome),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.clone()))
    .collect();
    for (name, count) in init::COUNT_NAMES
        .iter()
        .zip(m.counts)
        .chain(init::SIZE_NAMES.iter().zip(m.sizes))
    {
        md.insert(name.to_string(), count.to_string());
    }

    let e = &f.experiment;
    let experiment: HashMap<String, String> = [
        ("startTime", format!("{:?}", e.start_time)),
        ("stopTime", format!("{:?}", e.stop_time)),
        ("stepSize", format!("{:?}", e.step_size)),
        ("tolerance", format!("{:?}", e.tolerance)),
        ("solver", e.solver.clone()),
        ("outputFormat", e.output_format.clone()),
        ("variableFilter", e.variable_filter.clone()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();

    let enumerations = f.enumerations.into_iter().map(|en| (en.name, en.literals)).collect();

    let mut groups: [Vec<Option<XmlVar>>; init::CLASS_TYPES.len()] = Default::default();
    for v in f.variables {
        let class_index = v.class_index.max(0) as usize;
        let slot = &mut groups[v.class_type as usize];
        if slot.len() <= class_index {
            slot.resize_with(class_index + 1, || None);
        }
        slot[class_index] = Some(XmlVar::new(v));
    }
    InitXml {
        groups,
        md,
        experiment,
        enumerations,
    }
}
