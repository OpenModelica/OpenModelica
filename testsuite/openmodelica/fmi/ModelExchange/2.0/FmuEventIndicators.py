"""Set the continuous state, read the event indicators and then a variable.

usage: FmuEventIndicators.py <fmu> <output_txt>
"""
import ctypes
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Model


def main(fmu, output):
    md = read_model_description(fmu)
    y = next(v.valueReference for v in md.modelVariables if v.name == "y")
    m = FMU2Model(guid=md.guid, unzipDirectory=extract(fmu),
                  modelIdentifier=md.modelExchange.modelIdentifier, instanceName="instance")
    m.instantiate()
    m.setupExperiment(startTime=0.0)
    m.enterInitializationMode()
    m.exitInitializationMode()
    while m.newDiscreteStates()[0]:
        pass
    m.enterContinuousTimeMode()
    x = (ctypes.c_double * 1)()
    z = (ctypes.c_double * md.numberOfEventIndicators)()
    lines = []
    for value in [0.25, 0.75]:
        x[0] = value
        m.setTime(value)
        m.setContinuousStates(x, len(x))
        m.getEventIndicators(z, len(z))
        lines.append("x %g: positive %s, y %g" % (value, z[0] > 0, m.getReal([y])[0]))
    m.terminate()
    m.freeInstance()
    with open(output, "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
