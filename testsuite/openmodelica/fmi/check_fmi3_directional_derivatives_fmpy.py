#!/usr/bin/env python3
"""Check new-backend FMI 3 forward products, including parameter seeds."""

import sys
from tempfile import TemporaryDirectory
from xml.etree import ElementTree
from zipfile import ZipFile

from fmpy import extract, read_model_description
from fmpy.fmi1 import FMICallException
from fmpy.fmi3 import FMU3Model, fmi3Float64

from check_fmi3_adjoint_derivatives_fmpy import check


def main(filename, mode):
    md = read_model_description(filename, validate=False)
    # FMPy 0.3.32 exposes the FMI2 singular attribute, but does not parse the
    # FMI3 plural directional capability. Check the standard XML directly.
    with ZipFile(filename) as archive:
        interface = ElementTree.fromstring(archive.read("modelDescription.xml")).find("ModelExchange")
        assert interface.get("providesDirectionalDerivatives") == "true"
    vr = {v.name: v.valueReference for v in md.modelVariables}
    derivatives = {
        v.derivative.valueReference: v.valueReference
        for v in md.modelVariables if v.derivative is not None
    }
    unknowns = [derivatives[vr["x"]], derivatives[vr["z"]], vr["y"], vr["x"]]
    knowns = [vr[n] for n in ("x", "z", "u")]
    with TemporaryDirectory(prefix="directional-smoke-") as directory:
        extract(filename, unzipdir=directory)
        fmu = FMU3Model(guid=md.guid, unzipDirectory=directory,
                        modelIdentifier=md.modelExchange.modelIdentifier)
        fmu.instantiate(logMessage=lambda *args: None)
        try:
            fmu.enterInitializationMode(startTime=0.0)
            fmu.setFloat64([vr["u"]], [0.5])
            fmu.exitInitializationMode()
            for _ in range(10):
                update = fmu.updateDiscreteStates()
                assert not update[1]
                if not update[0]:
                    break
            else:
                raise AssertionError("Initial event iteration did not converge")
            fmu.enterContinuousTimeMode()

            def forward(unknown, known, seed):
                return fmu.getDirectionalDerivative(
                    unknowns=unknown, knowns=known, seed=seed,
                    nSensitivity=len(unknown))

            for seed, expected in [
                ([1., 0., 0.], [-2., 7., 17., 1.]),
                ([0., 1., 0.], [3., -11., 19., 0.]),
                ([0., 0., 1.], [5., 13., 23., 0.]),
                ([2., -3., 5.], [12., 112., 92., 2.]),
                ([0., 0., 0.], [0.] * 4),
            ]:
                check(forward(unknowns, knowns, seed), expected)
            check(forward(unknowns[::-1], knowns[::-1], [5., -3., 2.]),
                  [2., 92., 112., 12.])
            check(forward([vr["y"]], [vr["u"]], [1.]), [23.])
            check(forward(unknowns, [vr["x"], vr["x"]], [2., -1.]),
                  [-2., 7., 17., 1.])
            check(forward([vr["y"], vr["y"]], knowns, [0., 0., 1.]), [23., 23.])

            if mode == "parameters":
                parameters = [vr[n] for n in ("p", "q", "unused")]
                check(forward(unknowns, parameters, [2., -3., 5.]), [2., -1.5, 0., 0.])
                check(forward(unknowns, knowns + parameters, [2., -3., 5., 2., -3., 5.]),
                      [14., 110.5, 92., 2.])
                check(forward(unknowns[::-1], parameters[::-1], [5., -3., 2.]),
                      [0., 0., -1.5, 2.])
                check(forward(unknowns, [vr["unused"]], [1.]), [0.] * 4)
                states = sorted(("x", "z"), key=vr.__getitem__)
                values = {"x": 4., "z": -1.}
                fmu.setContinuousStates((fmi3Float64 * 2)(*(values[s] for s in states)), 2)
                fmu.setFloat64([vr["u"]], [2.])
                check(forward(unknowns, parameters, [2., -3., 5.]), [8., -6., 0., 0.])
                check(forward(unknowns, parameters, [0., 0., 0.]), [0.] * 4)
                # Both passes are independently generated and retain consistent axes.
                assert md.modelExchange.providesAdjointDerivatives
                check(fmu.getAdjointDerivative(unknowns=unknowns, knowns=knowns,
                      seed=[2., -3., 5., 7.], nSensitivity=3), [67., 134., 86.])
                check(fmu.getAdjointDerivative(unknowns=unknowns, knowns=parameters,
                      seed=[2., -3., 5., 7.], nSensitivity=3), [8., -6., 0.])
                check(forward(unknowns, parameters, [2., -3., 5.]), [8., -6., 0., 0.])
                check(fmu.getAdjointDerivative(unknowns=unknowns, knowns=parameters,
                      seed=[0., 0., 0., 0.], nSensitivity=3), [0., 0., 0.])
                fmu.terminate()
            else:
                try:
                    forward(unknowns[:1], [vr["p"]], [1.])
                except FMICallException as error:
                    assert error.status == 3, error
                else:
                    raise AssertionError("Parameter derivatives enabled by default")
        finally:
            fmu.freeInstance()
    print("PASS: FMI 3 New Backend directional derivatives (" + mode + ")")


if __name__ == "__main__":
    main(*sys.argv[1:])