"""Simulates instances of one FMU in parallel threads and compares them with a serial run."""
import sys
from concurrent.futures import ThreadPoolExecutor

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave

path, out = sys.argv[1:]
directory = extract(path)
description = read_model_description(path)
vr = {v.name: v.valueReference for v in description.modelVariables}


def load(u):
    # Not in the threads: FMPy changes the working directory here.
    return FMU2Slave(guid=description.guid, unzipDirectory=directory, instanceName="i%g" % u,
                     modelIdentifier=description.coSimulation.modelIdentifier)


def simulate(fmu, u):
    # ctypes releases the GIL, so the FMI calls run in parallel.
    fmu.instantiate()
    fmu.setupExperiment(startTime=0.0)
    fmu.enterInitializationMode()
    fmu.setReal([vr["u"]], [u])
    fmu.exitInitializationMode()
    y = []
    for i in range(50):
        fmu.doStep(currentCommunicationPoint=i*0.1, communicationStepSize=0.1)
        y += fmu.getReal([vr["x"], vr["y"], vr["z"]])
    fmu.terminate()
    fmu.freeInstance()
    return y


values = [0.1 + 0.05*i for i in range(16)]
serial = [simulate(load(u), u) for u in values]
different = 0
with ThreadPoolExecutor(16) as pool:
    for _ in range(5):
        different += sum(p != s for p, s in zip(pool.map(simulate, map(load, values), values), serial))
with open(out, "w") as f:
    f.write("different results: %d of 80\n" % different)
