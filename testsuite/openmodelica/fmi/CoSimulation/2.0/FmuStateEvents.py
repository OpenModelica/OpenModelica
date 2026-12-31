"""Repeat a part of a simulation from a stored FMU state.

usage: FmuStateEvents.py <fmu> <output_txt>
"""
import sys

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave

REAL = ["x", "xs", "y", "d", "c"]


def equal(a, b):
    # the solver starts again after a restore
    return all(abs(u - v) < 1e-3 for r, s in zip(a, b) for u, v in zip(r, s))


def main(fmu, output):
    md = read_model_description(fmu)
    vr = {v.name: v.valueReference for v in md.modelVariables}
    path = extract(fmu)

    def instance(name):
        m = FMU2Slave(guid=md.guid, unzipDirectory=path,
                      modelIdentifier=md.coSimulation.modelIdentifier, instanceName=name)
        m.instantiate()
        m.setupExperiment(startTime=0.0)
        m.enterInitializationMode()
        m.exitInitializationMode()
        return m

    def run(m, start, stop):
        rows = []
        for i in range(start, stop):
            m.doStep(i / 5, 0.2)
            rows.append(m.getReal([vr[n] for n in REAL])
                        + m.getInteger([vr["n"]]) + m.getBoolean([vr["b"]]))
        return rows

    with open(output, "w") as f:
        m = instance("m")
        run(m, 0, 3)
        state = m.getFMUState()
        data = m.serializeFMUState(state)
        first = run(m, 3, 8)
        f.write("%s\n" % ["%.2f" % v for v in first[-1]])
        m.setFMUState(state)
        f.write("restored: %s\n" % equal(run(m, 3, 8), first))
        k = instance("k")
        k.setFMUState(k.deSerializeFMUstate(data))
        f.write("other instance: %s\n" % equal(run(k, 3, 8), first))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
