"""Instantiate the FMU, call SetDebugLogging, and write how many messages two
probes give: an unknown category (logStatusWarning) and an illegal call
(logStatusError).

usage: FmuSetDebugLogging.py <fmu> <output_txt>
"""
import sys
from ctypes import byref

from fmpy import extract, read_model_description
from fmpy.fmi2 import FMU2Slave, defaultCallbacks, fmi2CallbackFunctions, fmi2CallbackLoggerTYPE
from fmpy.fmi3 import FMU3Slave
from fmpy.logging import addLoggerProxy

CASES = [
    (True, []),
    (False, []),
    (False, [(True, [])]),
    (False, [(True, ["logStatusWarning"]), (True, ["logStatusError"])]),
    (True, [(False, ["logStatusWarning"])]),
    (True, [(False, []), (True, ["logStatusError"])]),
    (False, [(True, ["logAll"]), (False, ["logStatusError"])]),
]


def run(md, unzipdir, logging_on, calls):
    categories = []
    args = dict(unzipDirectory=unzipdir, modelIdentifier=md.coSimulation.modelIdentifier, instanceName="instance")
    if md.fmiVersion == "2.0":
        s = FMU2Slave(guid=md.guid, **args)
        callbacks = fmi2CallbackFunctions()
        callbacks.logger = fmi2CallbackLoggerTYPE(lambda env, name, status, cat, msg: categories.append(cat.decode()))
        callbacks.allocateMemory = defaultCallbacks.allocateMemory
        callbacks.freeMemory = defaultCallbacks.freeMemory
        addLoggerProxy(byref(callbacks))
        s.instantiate(callbacks=callbacks, loggingOn=logging_on)
    else:
        s = FMU3Slave(guid=md.instantiationToken, **args)
        s.instantiate(loggingOn=logging_on, logMessage=lambda env, status, cat, msg: categories.append(cat.decode()))
    for on, names in calls:
        s.setDebugLogging(on, names)
    del categories[:]
    s.setDebugLogging(True, ["noSuchCategory"])
    try:
        s.exitInitializationMode()
    except Exception:
        pass
    s.freeInstance()
    return "warnings %d, errors %d" % (categories.count("logStatusWarning"), categories.count("logStatusError"))


def main(fmu, output):
    md = read_model_description(fmu)
    unzipdir = extract(fmu)
    with open(output, "w") as f:
        for logging_on, calls in CASES:
            f.write("loggingOn=%d %-58s %s\n" % (logging_on, calls, run(md, unzipdir, logging_on, calls)))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
