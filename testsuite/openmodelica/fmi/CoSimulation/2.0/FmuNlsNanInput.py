"""Give the FMU a NaN input and read the output that depends on it.

usage: FmuNlsNanInput.py <fmu>
"""
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave


def main(fmu):
    md = read_model_description(fmu)
    refs = {v.name: v.valueReference for v in md.modelVariables}
    s = FMU2Slave(guid=md.guid, unzipDirectory=extract(fmu),
                  modelIdentifier=md.coSimulation.modelIdentifier, instanceName="instance")
    s.instantiate(loggingOn=True)
    s.setupExperiment(startTime=0.0)
    s.enterInitializationMode()
    s.exitInitializationMode()
    s.setReal([refs["u"]], [float("nan")])
    try:
        s.getReal([refs["y"]])
        print("no error")
    except Exception as e:
        print("error: %s" % e)


if __name__ == "__main__":
    main(sys.argv[1])
