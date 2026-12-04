"""Write the nominals of the continuous states in Initialization Mode and
after it.

usage: fmi3_nominals_initialization_mode.py <fmu> <output_txt>
"""
import sys
from ctypes import c_double

from fmpy import extract, read_model_description
from fmpy.fmi3 import FMU3Model


def nominals(s, nx):
    values = (c_double * nx)()
    s.getNominalsOfContinuousStates(values, nx)
    return ", ".join("%g" % v for v in values)


def main(fmu, output):
    md = read_model_description(fmu)
    vr = {v.name: v.valueReference for v in md.modelVariables}
    nx = md.numberOfContinuousStates
    s = FMU3Model(guid=md.instantiationToken, unzipDirectory=extract(fmu),
                  modelIdentifier=md.modelExchange.modelIdentifier, instanceName="instance")
    s.instantiate()
    s.setFloat64([vr["p"]], [200.0])
    s.enterInitializationMode(startTime=0.0)
    lines = ["Initialization Mode: " + nominals(s, nx)]
    s.exitInitializationMode()
    lines.append("Event Mode: " + nominals(s, nx))
    s.terminate()
    s.freeInstance()
    with open(output, "w") as f:
        f.writelines(line + "\n" for line in lines)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
