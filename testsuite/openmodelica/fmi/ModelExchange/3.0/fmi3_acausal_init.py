#!/usr/bin/env python3
"""Initialize a --fmuAcausalComponent FMU with FMPy and print variables.

In ODE mode the FMU solves its own initial system, with the unconnected
terminals closed (flow = 0). In DAE mode (fmi-ls-dae) the importer solves the
initial system of what it connects, so the FMU keeps its start values.

Usage: fmi3_acausal_init.py <fmu> <ode|dae> <var> [<var> ...]
"""
import sys
import zipfile
import xml.etree.ElementTree as ET

from fmpy import extract, read_model_description
from fmpy.fmi3 import FMU3Model

LS_DAE = "extra/org.fmi-standard.fmi-ls-dae/fmi-ls-manifest.xml"


def main(fmu, mode, variables):
    md = read_model_description(fmu)
    with zipfile.ZipFile(fmu) as z:
        manifest = ET.fromstring(z.read(LS_DAE))
    enable = int(manifest.find("EnableDAEParameter").get("valueReference"))
    vrs = {v.name: v.valueReference for v in md.modelVariables}
    for v in md.modelVariables:
        for a in v.aliases:
            vrs[a.name] = v.valueReference

    inst = FMU3Model(guid=md.guid, unzipDirectory=extract(fmu),
                     modelIdentifier=md.modelExchange.modelIdentifier, instanceName="acausal")
    inst.instantiate()
    if mode == "dae":
        inst.enterConfigurationMode()
        inst.setBoolean([enable], [True])
        inst.exitConfigurationMode()
    inst.enterInitializationMode(startTime=0.0)
    inst.exitInitializationMode()
    print(mode + ": " + ", ".join("%s = %g" % (n, inst.getFloat64([vrs[n]])[0]) for n in variables))
    inst.terminate()
    inst.freeInstance()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
