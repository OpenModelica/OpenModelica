"""Simulate an FMU with constant inputs and with input derivatives.

usage: FmuInputsMixedTypes.py <fmu> <output_txt>
"""
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave


def main(fmu, output):
    md = read_model_description(fmu)
    vr = {v.name: v.valueReference for v in md.modelVariables}
    s = FMU2Slave(guid=md.guid, unzipDirectory=extract(fmu),
                  modelIdentifier=md.coSimulation.modelIdentifier, instanceName="instance")
    inputs = [vr[n] for n in ("u[1]", "u[2]", "w")]
    states = [vr[n] for n in ("x[1]", "x[2]", "x[3]")]
    s.instantiate()
    s.setupExperiment(startTime=0.0)
    s.enterInitializationMode()
    s.exitInitializationMode()

    with open(output, "w") as f:
        s.setReal(inputs, [1.0, 2.0, 3.0])
        s.doStep(0.0, 1.0)
        f.write("constant: " + " ".join("%.3f" % v for v in s.getReal(states)) + "\n")
        s.setRealInputDerivatives(inputs, [1, 1, 1], [2.0, 4.0, 6.0])
        s.doStep(1.0, 1.0)
        # the inputs are extrapolated to the end of the step
        f.write("inputs:   " + " ".join("%.3f" % v for v in s.getReal(inputs)) + "\n")
        s.terminate()
        s.freeInstance()
        f.write("done\n")


main(*sys.argv[1:])
