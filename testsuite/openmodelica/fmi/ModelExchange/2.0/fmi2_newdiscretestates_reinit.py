"""Move an FMU over two events, one that changes a continuous state and one that
does not, and write what fmi2NewDiscreteStates returns.
usage: fmi2_newdiscretestates_reinit.py <fmu> <output_txt>
"""
import sys
from ctypes import c_double

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Model


def main(fmu, output):
    md = read_model_description(fmu)
    names = [d.variable.derivative.name for d in md.derivatives]
    nx, nz = len(names), md.numberOfEventIndicators
    states, der, z = (c_double * nx)(), (c_double * nx)(), (c_double * nz)()
    m = FMU2Model(guid=md.guid, unzipDirectory=extract(fmu), instanceName="i",
                  modelIdentifier=md.modelExchange.modelIdentifier)
    m.instantiate()
    m.setupExperiment(startTime=0.0)
    m.enterInitializationMode()
    m.exitInitializationMode()

    def event_iteration():
        changed = False
        for _ in range(10):
            needed, _, _, values_changed, _, _ = m.newDiscreteStates()
            changed = changed or bool(values_changed)
            if not needed:
                break
        m.enterContinuousTimeMode()
        return changed

    def move(time, x):
        m.setTime(time)
        m.getContinuousStates(states, nx)
        states[names.index("x")] = x
        m.setContinuousStates(states, nx)
        m.getDerivatives(der, nx)
        m.getEventIndicators(z, nz)
        m.completedIntegratorStep()

    event_iteration()
    with open(output, "w") as out:
        for time, x in ((0.250001, 0.250001), (0.700001, 0.2)):
            move(time, x)
            m.enterEventMode()
            changed = event_iteration()
            m.getContinuousStates(states, nx)
            out.write("time=%g x=%g -> x=%g valuesOfContinuousStatesChanged=%d\n" % (
                time, x, states[names.index("x")], changed))
    m.terminate()
    m.freeInstance()


if __name__ == "__main__":
    main(*sys.argv[1:])
