"""Evaluate an FMU outside of the domain of its functions and in it again.

usage: FmuDomainError.py <fmu> <output_txt>
"""
import ctypes
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Model

STATUS = ["OK", "Warning", "Discard", "Error", "Fatal"]


def main(fmu, output):
    md = read_model_description(fmu)
    vr = {v.name: v.valueReference for v in md.modelVariables}
    m = FMU2Model(guid=md.guid, unzipDirectory=extract(fmu),
                  modelIdentifier=md.modelExchange.modelIdentifier, instanceName="instance")
    m.instantiate()
    m.setupExperiment(startTime=0.0)
    m.enterInitializationMode()
    m.exitInitializationMode()
    m.newDiscreteStates()
    m.enterContinuousTimeMode()

    def status(function, *args):
        # the function of the FMU itself: FMPy raises an exception if the status is not OK
        return STATUS[m.dll[function](m.component, *args)]

    x = (ctypes.c_double * 1)()
    dx = (ctypes.c_double * 1)()
    y = (ctypes.c_double * 1)()
    vry = (ctypes.c_uint * 1)(vr["y"])
    with open(output, "w") as f:
        for value in (0.5, 2.0, 5.0, 0.5):
            x[0] = value
            m.setContinuousStates(x, 1)
            der = status("fmi2GetDerivatives", dx, ctypes.c_size_t(1))
            m.setContinuousStates(x, 1)
            get = status("fmi2GetReal", vry, ctypes.c_size_t(1), y)
            f.write("x = %g: fmi2GetDerivatives %s%s, fmi2GetReal %s%s\n" % (
                value, der, " %.4f" % dx[0] if der == "OK" else "", get, " %.4f" % y[0] if get == "OK" else ""))
    m.terminate()
    m.freeInstance()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
