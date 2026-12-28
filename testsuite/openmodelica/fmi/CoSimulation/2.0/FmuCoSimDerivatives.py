"""Directional derivatives of a Co-Simulation FMU at a communication point.

usage: FmuCoSimDerivatives.py <fmu> <output_txt>
"""
import shutil
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave

fmu_file, out_file = sys.argv[1:]
md = read_model_description(fmu_file)
directory = extract(fmu_file)
vr = {v.name: v.valueReference for v in md.modelVariables}

fmu = FMU2Slave(guid=md.guid, unzipDirectory=directory,
                modelIdentifier=md.coSimulation.modelIdentifier, instanceName="i")
fmu.instantiate()
fmu.setupExperiment(startTime=0.0)
fmu.enterInitializationMode()
fmu.setReal([vr["u"]], [0.5])
fmu.exitInitializationMode()
for i in range(10):
    fmu.doStep(0.1*i, 0.1)

x, = fmu.getReal([vr["x"]])
unknowns = [vr["der(x)"], vr["y"]]
du = list(fmu.getDirectionalDerivative(unknowns, [vr["u"]], [1.0]))
dx = list(fmu.getDirectionalDerivative(unknowns, [vr["x"]], [1.0]))
fmu.terminate()
fmu.freeInstance()
shutil.rmtree(directory, ignore_errors=True)

with open(out_file, "w") as out:
    out.write(f"providesDirectionalDerivative: ME {md.modelExchange.providesDirectionalDerivative}, "
              f"CS {md.coSimulation.providesDirectionalDerivative}\n")
    out.write(f"d(der(x), y)/du = {du}\n")
    out.write(f"d(der(x), y)/dx is correct: {abs(dx[0] + 2*x) < 1e-9 and abs(dx[1] - 2) < 1e-9}\n")
