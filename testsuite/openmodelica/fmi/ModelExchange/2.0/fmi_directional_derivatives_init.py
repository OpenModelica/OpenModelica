import sys

from fmpy import extract, read_model_description
from fmpy.fmi1 import FMICallException
from fmpy.fmi2 import FMU2Model, fmi2Error

name, out = sys.argv[1:3]
md = read_model_description(name + ".fmu")
folder = extract(name + ".fmu")
vr = {v.name: v.valueReference for v in md.modelVariables}


def directional(initialized, unknowns, knowns):
    fmu = FMU2Model(guid=md.guid, unzipDirectory=folder,
                    modelIdentifier=md.modelExchange.modelIdentifier, instanceName="dd")
    fmu.instantiate()
    fmu.setupExperiment(startTime=0.0)
    fmu.enterInitializationMode()
    if initialized:
        fmu.exitInitializationMode()
    try:
        d = fmu.getDirectionalDerivative([vr[u] for u in unknowns], [vr[k] for k in knowns],
                                         [1.0] * len(knowns))
        return [round(x, 9) for x in d]
    except FMICallException as e:
        if e.function != "fmi2GetDirectionalDerivative" or e.status != fmi2Error:
            raise
        return "error"
    finally:
        fmu.freeInstance()


CASES = {
    False: ((("x", "der(x)", "y"), ("u1",)),
            (("x", "der(x)", "y"), ("u2",)),
            (("y",), ("u1", "u2")),
            (("y",), ("p",)),
            (("y",), ("x",))),
    True: ((("der(x)", "y"), ("u1",)),
           (("der(x)", "y"), ("u2",)),
           (("der(x)", "y"), ("x",)),
           (("y",), ("p",)),
           (("x",), ("u1",))),
}

if name == "fmi_directional_derivatives_clocked":
    CASES = {True: ((("der(x)", "y"), ("u",)),
                    (("der(x)", "y"), ("x",)))}

with open(out, "w") as f:
    for initialized, cases in CASES.items():
        f.write("after Initialization Mode\n" if initialized else "Initialization Mode\n")
        for unknowns, knowns in cases:
            f.write("%s / %s: %s\n" % (", ".join(unknowns), ", ".join(knowns),
                                       directional(initialized, unknowns, knowns)))
