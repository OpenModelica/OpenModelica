"""Initialize an FMU with nan as the guess of a nonlinear system.

usage: FmuNanGuess.py <fmu> <output_txt>
"""
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Model


def main(fmu, output):
    md = read_model_description(fmu)
    vr = {v.name: v.valueReference for v in md.modelVariables}
    m = FMU2Model(guid=md.guid, unzipDirectory=extract(fmu),
                  modelIdentifier=md.modelExchange.modelIdentifier, instanceName="instance")
    m.instantiate()
    m.setupExperiment(startTime=0.0)
    m.setReal([vr["guess"]], [float("nan")])
    # the function of the FMU itself: FMPy raises an exception if the status is not OK
    m.dll["fmi2EnterInitializationMode"](m.component)
    status = m.dll["fmi2ExitInitializationMode"](m.component)
    with open(output, "w") as f:
        f.write("fmi2ExitInitializationMode: %s\n" % ("error" if status >= 2 else "OK"))
    m.freeInstance()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
