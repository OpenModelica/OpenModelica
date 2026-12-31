"""Euler steps that do not ask for the derivatives before the step is completed."""

import ctypes
import math
import shutil
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Model

description = read_model_description(sys.argv[1])
directory = extract(sys.argv[1])
d = [v.valueReference for v in description.modelVariables if v.name == "d"]
nx = description.numberOfContinuousStates

fmu = FMU2Model(guid=description.guid, unzipDirectory=directory,
                modelIdentifier=description.modelExchange.modelIdentifier, instanceName="fmu")
fmu.instantiate()
fmu.setupExperiment(startTime=0.0)
fmu.enterInitializationMode()
fmu.exitInitializationMode()
while fmu.newDiscreteStates()[0]:
    pass
fmu.enterContinuousTimeMode()

x = (ctypes.c_double * nx)()
dx = (ctypes.c_double * nx)()
fmu.getContinuousStates(x, nx)

h = 2.0 ** -7
error = 0.0
for step in range(1, 257):
    fmu.getDerivatives(dx, nx)
    t = step * h
    fmu.setTime(t)
    for i in range(nx):
        x[i] += h * dx[i]
    fmu.setContinuousStates(x, nx)
    fmu.completedIntegratorStep()
    if t >= 0.5:
        error = max(error, abs(fmu.getReal(d)[0] - math.sin(3 * (t - 0.25))))

fmu.terminate()
fmu.freeInstance()
shutil.rmtree(directory, ignore_errors=True)

with open(sys.argv[2], "w") as out:
    out.write("error of delay(u, 0.25) < 1e-9: %s\n" % (error < 1e-9))
